//! Allocation-free FIX 4.2 / 4.4 `tag=value\x01` cursor scanner, zero-heap ASCII integer and
//! fixed-point decimal parsers, and stack-buffer outbound order encoders (`WR02`).

use stratyx_book::TimeInForce;
use stratyx_core::{ClientOrderId, Error, LotQty, PriceTicks, Result, Side};

/// Standard FIX SOH (`Start of Header`, `0x01`) field delimiter byte.
pub const FIX_SOH: u8 = 0x01;

/// Borrowed `(tag, value)` pair decoded from a raw FIX message buffer without heap allocation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FixField<'a> {
    /// Numeric FIX tag (for example `35` for `MsgType`, `11` for `ClOrdID`, `44` for `Price`).
    pub tag: u32,
    /// Raw ASCII value slice preceding `\x01`.
    pub value: &'a [u8],
}

/// Computes the 3-digit FIX Tag 10 modulo-256 byte sum over `payload_before_tag10`.
#[must_use]
pub fn fix_checksum(payload_before_tag10: &[u8]) -> u8 {
    let mut sum = 0_u8;
    for &b in payload_before_tag10 {
        sum = sum.wrapping_add(b);
    }
    sum
}

/// Parses an unsigned 64-bit integer directly from a raw FIX ASCII byte slice (`0` allocations).
///
/// # Errors
///
/// Returns [`Error::ProtocolDecode`] if `raw` is empty, contains non-digits, or overflows `u64`.
pub fn parse_fix_u64(raw: &[u8]) -> Result<u64> {
    if raw.is_empty() {
        return Err(Error::ProtocolDecode {
            protocol: "FIX",
            reason: String::from("empty integer field"),
        });
    }
    let mut acc = 0_u64;
    for &b in raw {
        if !b.is_ascii_digit() {
            return Err(Error::ProtocolDecode {
                protocol: "FIX",
                reason: String::from("non-digit byte in unsigned FIX integer"),
            });
        }
        acc = acc
            .checked_mul(10)
            .and_then(|v| v.checked_add(u64::from(b - b'0')))
            .ok_or_else(|| Error::ProtocolDecode {
                protocol: "FIX",
                reason: String::from("u64 overflow in FIX integer"),
            })?;
    }
    Ok(acc)
}

/// Parses a signed 64-bit integer directly from a raw FIX ASCII byte slice (`0` allocations).
///
/// # Errors
///
/// Returns [`Error::ProtocolDecode`] on malformed ASCII digits or `i64` overflow.
pub fn parse_fix_i64(raw: &[u8]) -> Result<i64> {
    if raw.is_empty() {
        return Err(Error::ProtocolDecode {
            protocol: "FIX",
            reason: String::from("empty signed integer field"),
        });
    }
    let (neg, digits) = match raw[0] {
        b'-' => (true, &raw[1..]),
        b'+' => (false, &raw[1..]),
        _ => (false, raw),
    };
    let mag = parse_fix_u64(digits)?;
    if neg {
        if mag == (i64::MAX as u64) + 1 {
            Ok(i64::MIN)
        } else {
            i64::try_from(mag)
                .map(|v| -v)
                .map_err(|_| Error::ProtocolDecode {
                    protocol: "FIX",
                    reason: String::from("i64 negative overflow"),
                })
        }
    } else {
        i64::try_from(mag).map_err(|_| Error::ProtocolDecode {
            protocol: "FIX",
            reason: String::from("i64 positive overflow"),
        })
    }
}

/// Parses a decimal ASCII FIX price/size string (e.g. `b"150.25"`) directly into a fixed-point
/// integer scaled by $10^{\text{scale\_decimals}}$ (`15_025` for `scale_decimals = 2`) without
/// heap strings or IEEE-754 float intermediate rounding!
///
/// # Errors
///
/// Returns [`Error::ProtocolDecode`] on invalid digits, excess fractional precision, or overflow.
pub fn parse_fix_decimal_scaled(raw: &[u8], scale_decimals: u32) -> Result<i64> {
    if raw.is_empty() || scale_decimals > 12 {
        return Err(Error::ProtocolDecode {
            protocol: "FIX",
            reason: String::from("empty FIX decimal or unsupported scale_decimals > 12"),
        });
    }
    let (neg, body) = match raw[0] {
        b'-' => (true, &raw[1..]),
        b'+' => (false, &raw[1..]),
        _ => (false, raw),
    };
    if body.is_empty() {
        return Err(Error::ProtocolDecode {
            protocol: "FIX",
            reason: String::from("missing digits after sign in FIX decimal"),
        });
    }

    let mut acc = 0_i64;
    let mut seen_dot = false;
    let mut frac_digits = 0_u32;
    let mut seen_digit = false;

    for &b in body {
        if b == b'.' {
            if seen_dot {
                return Err(Error::ProtocolDecode {
                    protocol: "FIX",
                    reason: String::from("multiple decimal points in FIX decimal"),
                });
            }
            seen_dot = true;
            continue;
        }
        if !b.is_ascii_digit() {
            return Err(Error::ProtocolDecode {
                protocol: "FIX",
                reason: String::from("non-digit character in FIX decimal"),
            });
        }
        seen_digit = true;
        if seen_dot {
            frac_digits += 1;
            if frac_digits > scale_decimals {
                return Err(Error::ProtocolDecode {
                    protocol: "FIX",
                    reason: String::from("fractional digits exceed target tick scale"),
                });
            }
        }
        acc = acc
            .checked_mul(10)
            .and_then(|v| v.checked_add(i64::from(b - b'0')))
            .ok_or_else(|| Error::ProtocolDecode {
                protocol: "FIX",
                reason: String::from("fixed-point overflow in FIX decimal"),
            })?;
    }

    if !seen_digit {
        return Err(Error::ProtocolDecode {
            protocol: "FIX",
            reason: String::from("FIX decimal contained no digits"),
        });
    }

    for _ in frac_digits..scale_decimals {
        acc = acc.checked_mul(10).ok_or_else(|| Error::ProtocolDecode {
            protocol: "FIX",
            reason: String::from("fixed-point scaling overflow in FIX decimal"),
        })?;
    }

    Ok(if neg { -acc } else { acc })
}

/// Zero-allocation forward iterator over `tag=value\x01` fields in a raw FIX packet.
#[derive(Debug, Clone, Copy)]
pub struct FixTagCursor<'a> {
    remaining: &'a [u8],
}

impl<'a> FixTagCursor<'a> {
    /// Wraps a raw FIX wire slice.
    #[must_use]
    pub const fn new(raw: &'a [u8]) -> Self {
        Self { remaining: raw }
    }

    /// Advances to and decodes the next [`FixField`], returning `Ok(None)` at end of buffer.
    ///
    /// # Errors
    ///
    /// Returns [`Error::ProtocolDecode`] if `=` or `\x01` is missing or the numeric tag is invalid.
    pub fn next_field(&mut self) -> Result<Option<FixField<'a>>> {
        if self.remaining.is_empty() {
            return Ok(None);
        }
        let eq_pos = self
            .remaining
            .iter()
            .position(|&b| b == b'=')
            .ok_or_else(|| Error::ProtocolDecode {
                protocol: "FIX",
                reason: String::from("missing '=' tag separator"),
            })?;
        let tag_u64 = parse_fix_u64(&self.remaining[..eq_pos])?;
        let tag = u32::try_from(tag_u64).map_err(|_| Error::ProtocolDecode {
            protocol: "FIX",
            reason: String::from("FIX tag exceeds u32"),
        })?;
        let after_eq = &self.remaining[eq_pos + 1..];
        let soh_pos =
            after_eq
                .iter()
                .position(|&b| b == FIX_SOH)
                .ok_or_else(|| Error::ProtocolDecode {
                    protocol: "FIX",
                    reason: String::from("missing SOH (0x01) field terminator"),
                })?;
        let value = &after_eq[..soh_pos];
        self.remaining = &after_eq[soh_pos + 1..];
        Ok(Some(FixField { tag, value }))
    }
}

/// Borrowed session-level FIX 4.2 / 4.4 routing parameters used by outbound stack encoders.
#[derive(Debug, Clone, Copy)]
pub struct FixSessionHeader<'a> {
    /// Protocol begin string (`b"FIX.4.2"` or `b"FIX.4.4"`).
    pub begin_string: &'a [u8],
    /// Tag 49 `SenderCompID`.
    pub sender_comp_id: &'a [u8],
    /// Tag 56 `TargetCompID`.
    pub target_comp_id: &'a [u8],
    /// Tag 34 outbound `MsgSeqNum`.
    pub msg_seq_num: u64,
    /// Tag 52 UTC timestamp ASCII (`b"20261221-06:30:00.000"`).
    pub sending_time_utc: &'a [u8],
}

/// Stack-resident `NewOrderSingle` (`35=D`) parameters encoded without heap allocations.
#[derive(Debug, Clone, Copy)]
pub struct FixNewOrderSingle<'a> {
    /// Tag 11 `ClOrdID`.
    pub cl_ord_id: ClientOrderId,
    /// Tag 55 ASCII instrument symbol (`b"AAPL"`).
    pub symbol: &'a [u8],
    /// Tag 54 side (`Buy -> '1'`, `Sell -> '2'`).
    pub side: Side,
    /// Tag 38 order quantity in integer lots.
    pub qty: LotQty,
    /// Optional limit price (`Some` -> `40=2` Limit with `scale_decimals`; `None` -> `40=1` Market).
    pub limit_price: Option<(PriceTicks, u32)>,
    /// Tag 59 `TimeInForce`.
    pub tif: TimeInForce,
}

/// Stack-resident `OrderCancelRequest` (`35=F`) parameters.
#[derive(Debug, Clone, Copy)]
pub struct FixCancelRequest<'a> {
    /// Tag 11 new cancel request `ClOrdID`.
    pub cancel_cl_ord_id: ClientOrderId,
    /// Tag 41 original working order `OrigClOrdID`.
    pub orig_cl_ord_id: ClientOrderId,
    /// Tag 55 ASCII instrument symbol.
    pub symbol: &'a [u8],
    /// Tag 54 side.
    pub side: Side,
}

struct SliceWriter<'a> {
    buf: &'a mut [u8],
    pos: usize,
}

impl<'a> SliceWriter<'a> {
    fn new(buf: &'a mut [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    fn push_bytes(&mut self, bytes: &[u8]) -> Result<()> {
        if self.pos + bytes.len() > self.buf.len() {
            return Err(Error::ProtocolDecode {
                protocol: "FIX_ENCODE",
                reason: String::from("outbound FIX buffer capacity too small"),
            });
        }
        self.buf[self.pos..self.pos + bytes.len()].copy_from_slice(bytes);
        self.pos += bytes.len();
        Ok(())
    }

    fn push_u64(&mut self, mut val: u64) -> Result<()> {
        let mut tmp = [0_u8; 20];
        let mut idx = 20;
        if val == 0 {
            idx -= 1;
            tmp[idx] = b'0';
        } else {
            while val > 0 {
                idx -= 1;
                tmp[idx] = b'0' + (val % 10) as u8;
                val /= 10;
            }
        }
        self.push_bytes(&tmp[idx..])
    }

    fn push_scaled_decimal(&mut self, ticks: i64, decimals: u32) -> Result<()> {
        let mag = if ticks < 0 {
            self.push_bytes(b"-")?;
            ticks.unsigned_abs()
        } else {
            ticks as u64
        };
        if decimals == 0 {
            return self.push_u64(mag);
        }
        let mut scale = 1_u64;
        for _ in 0..decimals {
            scale = scale.saturating_mul(10);
        }
        let whole = mag / scale;
        let mut frac = mag % scale;
        self.push_u64(whole)?;
        self.push_bytes(b".")?;
        let d = (decimals as usize).min(12);
        let mut fbuf = [b'0'; 12];
        for slot in (0..d).rev() {
            fbuf[slot] = b'0' + (frac % 10) as u8;
            frac /= 10;
        }
        self.push_bytes(&fbuf[..d])
    }

    fn tag_bytes(&mut self, tag: &[u8], val: &[u8]) -> Result<()> {
        self.push_bytes(tag)?;
        self.push_bytes(b"=")?;
        self.push_bytes(val)?;
        self.push_bytes(&[FIX_SOH])
    }

    fn tag_u64(&mut self, tag: &[u8], val: u64) -> Result<()> {
        self.push_bytes(tag)?;
        self.push_bytes(b"=")?;
        self.push_u64(val)?;
        self.push_bytes(&[FIX_SOH])
    }
}

fn begin_fix_frame<'a>(
    out: &'a mut [u8],
    session: &FixSessionHeader<'_>,
    msg_type: &[u8],
) -> Result<(SliceWriter<'a>, usize)> {
    let mut w = SliceWriter::new(out);
    w.tag_bytes(b"8", session.begin_string)?;
    // Reserve fixed 5-digit zero-padded BodyLength `9=00000\x01` for O(1) in-place backpatching!
    w.push_bytes(b"9=00000\x01")?;
    let body_start = w.pos;
    w.tag_bytes(b"35", msg_type)?;
    w.tag_bytes(b"49", session.sender_comp_id)?;
    w.tag_bytes(b"56", session.target_comp_id)?;
    w.tag_u64(b"34", session.msg_seq_num)?;
    w.tag_bytes(b"52", session.sending_time_utc)?;
    Ok((w, body_start))
}

fn finalize_fix_frame(mut w: SliceWriter<'_>, body_start: usize) -> Result<usize> {
    let body_len = w.pos.saturating_sub(body_start);
    if body_len > 99_999 {
        return Err(Error::ProtocolDecode {
            protocol: "FIX_ENCODE",
            reason: String::from("FIX BodyLength exceeds 5-digit stack header slot"),
        });
    }
    // `9=` sits at `body_start - 6`, digits occupy `[body_start - 6 .. body_start - 1]`
    let mut rem = body_len;
    for slot in (body_start - 6..body_start - 1).rev() {
        w.buf[slot] = b'0' + (rem % 10) as u8;
        rem /= 10;
    }
    let csum = fix_checksum(&w.buf[..w.pos]);
    let trailer = [
        b'1',
        b'0',
        b'=',
        b'0' + (csum / 100),
        b'0' + ((csum / 10) % 10),
        b'0' + (csum % 10),
        FIX_SOH,
    ];
    w.push_bytes(&trailer)?;
    Ok(w.pos)
}

/// Encodes a complete FIX 4.2/4.4 `NewOrderSingle (35=D)` message into `out` with **0 heap allocations**.
///
/// # Errors
///
/// Returns [`Error::ProtocolDecode`] or [`Error::Validation`] if `qty <= 0` or `out` is too small.
pub fn encode_fix_new_order_single(
    session: &FixSessionHeader<'_>,
    order: &FixNewOrderSingle<'_>,
    out: &mut [u8],
) -> Result<usize> {
    if order.qty.0 <= 0 {
        return Err(Error::invalid("fix.order_qty", "qty must be > 0"));
    }
    let (mut w, body_start) = begin_fix_frame(out, session, b"D")?;
    w.tag_u64(b"11", order.cl_ord_id.0)?;
    w.tag_bytes(b"21", b"1")?; // Automated execution, private, no broker intervention
    w.tag_bytes(b"55", order.symbol)?;
    w.tag_bytes(
        b"54",
        match order.side {
            Side::Buy => b"1",
            Side::Sell => b"2",
        },
    )?;
    w.tag_bytes(b"60", session.sending_time_utc)?;
    w.tag_u64(b"38", order.qty.0 as u64)?;

    match order.limit_price {
        None => w.tag_bytes(b"40", b"1")?,
        Some((px, scale_decimals)) => {
            w.tag_bytes(b"40", b"2")?;
            w.push_bytes(b"44=")?;
            w.push_scaled_decimal(px.0, scale_decimals)?;
            w.push_bytes(&[FIX_SOH])?;
        }
    }

    let tif_code: &[u8] = match order.tif {
        TimeInForce::Day => b"0",
        TimeInForce::Gtc => b"1",
        TimeInForce::Ioc => b"3",
        TimeInForce::Fok => b"4",
        TimeInForce::Gtd { .. } => b"6",
    };
    w.tag_bytes(b"59", tif_code)?;
    finalize_fix_frame(w, body_start)
}

/// Encodes a complete FIX 4.2/4.4 `OrderCancelRequest (35=F)` into `out` with **0 heap allocations**.
///
/// # Errors
///
/// Returns [`Error::ProtocolDecode`] if `out` is too small.
pub fn encode_fix_cancel_request(
    session: &FixSessionHeader<'_>,
    req: &FixCancelRequest<'_>,
    out: &mut [u8],
) -> Result<usize> {
    let (mut w, body_start) = begin_fix_frame(out, session, b"F")?;
    w.tag_u64(b"11", req.cancel_cl_ord_id.0)?;
    w.tag_u64(b"41", req.orig_cl_ord_id.0)?;
    w.tag_bytes(b"55", req.symbol)?;
    w.tag_bytes(
        b"54",
        match req.side {
            Side::Buy => b"1",
            Side::Sell => b"2",
        },
    )?;
    w.tag_bytes(b"60", session.sending_time_utc)?;
    finalize_fix_frame(w, body_start)
}

/// Encodes a FIX `Heartbeat (35=0)` (echoing optional `test_req_id` Tag 112) into `out` (`0` allocations).
///
/// # Errors
///
/// Returns [`Error::ProtocolDecode`] if `out` is too small.
pub fn encode_fix_heartbeat(
    session: &FixSessionHeader<'_>,
    test_req_id: Option<&[u8]>,
    out: &mut [u8],
) -> Result<usize> {
    let (mut w, body_start) = begin_fix_frame(out, session, b"0")?;
    if let Some(id) = test_req_id {
        w.tag_bytes(b"112", id)?;
    }
    finalize_fix_frame(w, body_start)
}
