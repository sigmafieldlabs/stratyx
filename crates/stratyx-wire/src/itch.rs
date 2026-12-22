//! Zero-copy `MoldUDP64` datagram framing and `NASDAQ TotalView-ITCH 5.0` order-book decoders (`WR01`).

use stratyx_book::BookEvent;
use stratyx_core::{
    Error, EventTimestamps, LotQty, PriceTicks, Result, Side, SymbolId, UnixNanos, VenueOrderId,
};

/// `MoldUDP64` `message_count` sentinel indicating clean End-of-Session (`0xFFFF`).
pub const MOLDUDP64_END_OF_SESSION: u16 = 0xFFFF;

/// 20-byte `MoldUDP64` downstream multicast packet header (`session[10] + seq[8] + count[2]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MoldUdp64Header {
    /// 10-byte ASCII session identifier.
    pub session: [u8; 10],
    /// Sequence number of the first message inside this UDP datagram.
    pub sequence_number: u64,
    /// Number of framed message blocks (`0` = heartbeat, `0xFFFF` = end of session).
    pub message_count: u16,
}

impl MoldUdp64Header {
    /// Fixed wire width (`20` bytes).
    pub const ENCODED_LEN: usize = 20;

    /// Returns `true` when `message_count == 0` (MoldUDP64 heartbeat packet).
    #[must_use]
    pub const fn is_heartbeat(&self) -> bool {
        self.message_count == 0
    }

    /// Returns `true` when `message_count == 0xFFFF` (End-of-Session packet).
    #[must_use]
    pub const fn is_end_of_session(&self) -> bool {
        self.message_count == MOLDUDP64_END_OF_SESSION
    }

    /// Encodes this header into a 20-byte big-endian stack array.
    #[must_use]
    pub fn encode(&self) -> [u8; Self::ENCODED_LEN] {
        let mut out = [0_u8; Self::ENCODED_LEN];
        out[0..10].copy_from_slice(&self.session);
        out[10..18].copy_from_slice(&self.sequence_number.to_be_bytes());
        out[18..20].copy_from_slice(&self.message_count.to_be_bytes());
        out
    }

    /// Decodes a 20-byte `MoldUDP64` header from `datagram`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::ProtocolDecode`] if `datagram.len() < 20`.
    pub fn decode(datagram: &[u8]) -> Result<Self> {
        if datagram.len() < Self::ENCODED_LEN {
            return Err(Error::ProtocolDecode {
                protocol: "MOLDUDP64",
                reason: String::from("MoldUDP64 header requires at least 20 bytes"),
            });
        }
        let mut session = [0_u8; 10];
        session.copy_from_slice(&datagram[0..10]);
        let sequence_number = u64::from_be_bytes([
            datagram[10],
            datagram[11],
            datagram[12],
            datagram[13],
            datagram[14],
            datagram[15],
            datagram[16],
            datagram[17],
        ]);
        let message_count = u16::from_be_bytes([datagram[18], datagram[19]]);
        Ok(Self {
            session,
            sequence_number,
            message_count,
        })
    }
}

/// Zero-allocation cursor walking length-prefixed ITCH payloads inside a `MoldUDP64` datagram.
#[derive(Debug, Clone, Copy)]
pub struct MoldUdp64Cursor<'a> {
    header: MoldUdp64Header,
    remaining_msgs: u16,
    next_seq: u64,
    payload: &'a [u8],
}

impl<'a> MoldUdp64Cursor<'a> {
    /// Parses the 20-byte `MoldUDP64` header and initializes a zero-copy message iterator.
    ///
    /// # Errors
    ///
    /// Returns [`Error::ProtocolDecode`] if `datagram.len() < 20`.
    pub fn new(datagram: &'a [u8]) -> Result<Self> {
        let header = MoldUdp64Header::decode(datagram)?;
        let count = if header.is_end_of_session() {
            0
        } else {
            header.message_count
        };
        Ok(Self {
            header,
            remaining_msgs: count,
            next_seq: header.sequence_number,
            payload: &datagram[MoldUdp64Header::ENCODED_LEN..],
        })
    }

    /// Parsed datagram header.
    #[must_use]
    pub const fn header(&self) -> MoldUdp64Header {
        self.header
    }

    /// Yields `(sequence_number, itch_message_slice)` for the next framed block (`0` allocations).
    ///
    /// # Errors
    ///
    /// Returns [`Error::ProtocolDecode`] if a message block length exceeds remaining UDP bytes.
    pub fn next_block(&mut self) -> Result<Option<(u64, &'a [u8])>> {
        if self.remaining_msgs == 0 {
            return Ok(None);
        }
        if self.payload.len() < 2 {
            return Err(Error::ProtocolDecode {
                protocol: "MOLDUDP64",
                reason: String::from("truncated 2-byte message length prefix"),
            });
        }
        let msg_len = u16::from_be_bytes([self.payload[0], self.payload[1]]) as usize;
        if self.payload.len() < 2 + msg_len {
            return Err(Error::ProtocolDecode {
                protocol: "MOLDUDP64",
                reason: String::from("message block exceeds remaining datagram bytes"),
            });
        }
        let block = &self.payload[2..2 + msg_len];
        self.payload = &self.payload[2 + msg_len..];
        let seq = self.next_seq;
        self.next_seq = self.next_seq.saturating_add(1);
        self.remaining_msgs -= 1;
        Ok(Some((seq, block)))
    }
}

/// Core NASDAQ TotalView-ITCH 5.0 order-book message type discriminants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ItchMessageType {
    /// `'S'` System Event Message (`12` bytes).
    SystemEvent,
    /// `'A'` Add Order — No MPID Attribution (`36` bytes).
    AddOrder,
    /// `'F'` Add Order with MPID Attribution (`40` bytes).
    AddOrderMpid,
    /// `'E'` Order Executed (`31` bytes).
    OrderExecuted,
    /// `'X'` Order Cancel (`23` bytes).
    OrderCancel,
    /// `'D'` Order Delete (`19` bytes).
    OrderDelete,
    /// `'U'` Order Replace (`35` bytes).
    OrderReplace,
    /// Unhandled or reference-data ITCH message code.
    Other(u8),
}

impl ItchMessageType {
    /// Maps a single ITCH message-type byte to [`ItchMessageType`].
    #[must_use]
    pub const fn from_byte(code: u8) -> Self {
        match code {
            b'S' => Self::SystemEvent,
            b'A' => Self::AddOrder,
            b'F' => Self::AddOrderMpid,
            b'E' => Self::OrderExecuted,
            b'X' => Self::OrderCancel,
            b'D' => Self::OrderDelete,
            b'U' => Self::OrderReplace,
            other => Self::Other(other),
        }
    }
}

/// Common 11-byte ITCH 5.0 message header (`msg_type[1] + locate[2] + tracking[2] + ts48[6]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItchHeader {
    /// Decoded message type.
    pub msg_type: ItchMessageType,
    /// Locate code identifying the security inside the session directory.
    pub stock_locate: u16,
    /// NASDAQ internal tracking number.
    pub tracking_number: u16,
    /// 48-bit big-endian nanoseconds since midnight.
    pub timestamp_ns: UnixNanos,
}

/// Decodes the common 11-byte ITCH 5.0 header from `buf`.
///
/// # Errors
///
/// Returns [`Error::ProtocolDecode`] if `buf.len() < 11`.
pub fn decode_itch_header(buf: &[u8]) -> Result<ItchHeader> {
    if buf.len() < 11 {
        return Err(Error::ProtocolDecode {
            protocol: "ITCH50",
            reason: String::from("ITCH 5.0 header requires at least 11 bytes"),
        });
    }
    let msg_type = ItchMessageType::from_byte(buf[0]);
    let stock_locate = u16::from_be_bytes([buf[1], buf[2]]);
    let tracking_number = u16::from_be_bytes([buf[3], buf[4]]);
    let ts48 = u64::from_be_bytes([0, 0, buf[5], buf[6], buf[7], buf[8], buf[9], buf[10]]);
    Ok(ItchHeader {
        msg_type,
        stock_locate,
        tracking_number,
        timestamp_ns: UnixNanos(ts48),
    })
}

fn encode_itch_header(out: &mut [u8], code: u8, stock_locate: u16, tracking: u16, ts: UnixNanos) {
    out[0] = code;
    out[1..3].copy_from_slice(&stock_locate.to_be_bytes());
    out[3..5].copy_from_slice(&tracking.to_be_bytes());
    let ts_be = ts.0.to_be_bytes();
    out[5..11].copy_from_slice(&ts_be[2..8]);
}

/// Decoded ITCH 5.0 `'A'` / `'F'` Add-Order payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItchAddOrder {
    /// Common 11-byte header.
    pub header: ItchHeader,
    /// Unique order reference number.
    pub order_ref: VenueOrderId,
    /// Buy (`'B'`) or Sell (`'S'`) side.
    pub side: Side,
    /// Displayed share quantity.
    pub shares: u32,
    /// Right-padded 8-byte ASCII stock symbol.
    pub stock_ascii: [u8; 8],
    /// Raw ITCH 4-decimal price (`$1.0000 = 10_000` units).
    pub price_raw_1e4: u32,
    /// Optional 4-byte Market Participant ID (`Some` for `'F'`, `None` for `'A'`).
    pub mpid: Option<[u8; 4]>,
}

impl ItchAddOrder {
    /// Encodes an ITCH 5.0 `'A'` (36-byte) AddOrder packet onto the stack (`0` allocations).
    #[must_use]
    pub fn encode_no_mpid(&self) -> [u8; 36] {
        let mut out = [0_u8; 36];
        encode_itch_header(
            &mut out,
            b'A',
            self.header.stock_locate,
            self.header.tracking_number,
            self.header.timestamp_ns,
        );
        out[11..19].copy_from_slice(&self.order_ref.0.to_be_bytes());
        out[19] = match self.side {
            Side::Buy => b'B',
            Side::Sell => b'S',
        };
        out[20..24].copy_from_slice(&self.shares.to_be_bytes());
        out[24..32].copy_from_slice(&self.stock_ascii);
        out[32..36].copy_from_slice(&self.price_raw_1e4.to_be_bytes());
        out
    }
}

/// Decoded ITCH 5.0 `'E'` Order-Executed payload (`31` bytes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItchOrderExecuted {
    /// Common 11-byte header.
    pub header: ItchHeader,
    /// Resting maker order reference number.
    pub order_ref: VenueOrderId,
    /// Executed share quantity.
    pub executed_shares: u32,
    /// Exchange match identifier.
    pub match_number: u64,
}

/// Decoded ITCH 5.0 `'X'` Order-Cancel payload (`23` bytes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItchOrderCancel {
    /// Common 11-byte header.
    pub header: ItchHeader,
    /// Order reference number.
    pub order_ref: VenueOrderId,
    /// Shares removed from displayed size.
    pub canceled_shares: u32,
}

/// Decoded ITCH 5.0 `'D'` Order-Delete payload (`19` bytes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItchOrderDelete {
    /// Common 11-byte header.
    pub header: ItchHeader,
    /// Removed order reference number.
    pub order_ref: VenueOrderId,
}

/// Decoded ITCH 5.0 `'U'` Order-Replace payload (`35` bytes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItchOrderReplace {
    /// Common 11-byte header.
    pub header: ItchHeader,
    /// Replaced original order reference number.
    pub original_order_ref: VenueOrderId,
    /// Newly assigned order reference number.
    pub new_order_ref: VenueOrderId,
    /// New total displayed share quantity.
    pub shares: u32,
    /// New raw ITCH 4-decimal price (`$1.0000 = 10_000` units).
    pub price_raw_1e4: u32,
}

/// Typed zero-heap ITCH 5.0 message representation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItchMessage {
    /// `'S'` System Event (`event_code` byte, e.g. `'O'` Start of Messages, `'Q'` Market Open).
    SystemEvent {
        /// Header.
        header: ItchHeader,
        /// System event code.
        event_code: u8,
    },
    /// `'A'` or `'F'` Add Order.
    AddOrder(ItchAddOrder),
    /// `'E'` Order Executed.
    OrderExecuted(ItchOrderExecuted),
    /// `'X'` Partial Order Cancel.
    OrderCancel(ItchOrderCancel),
    /// `'D'` Full Order Delete.
    OrderDelete(ItchOrderDelete),
    /// `'U'` Order Cancel/Replace.
    OrderReplace(ItchOrderReplace),
    /// Unhandled reference/administrative message type.
    Unhandled(ItchHeader),
}

fn read_be_u32(s: &[u8]) -> u32 {
    u32::from_be_bytes([s[0], s[1], s[2], s[3]])
}

fn read_be_u64(s: &[u8]) -> u64 {
    u64::from_be_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]])
}

fn decode_side(code: u8) -> Result<Side> {
    match code {
        b'B' => Ok(Side::Buy),
        b'S' => Ok(Side::Sell),
        _ => Err(Error::ProtocolDecode {
            protocol: "ITCH50",
            reason: String::from("invalid buy/sell indicator byte (expected 'B' or 'S')"),
        }),
    }
}

impl ItchMessage {
    /// Decodes a single framed ITCH 5.0 message slice without heap allocation.
    ///
    /// # Errors
    ///
    /// Returns [`Error::ProtocolDecode`] if `buf` is shorter than the message type's fixed spec.
    pub fn decode(buf: &[u8]) -> Result<Self> {
        let header = decode_itch_header(buf)?;
        match header.msg_type {
            ItchMessageType::SystemEvent => {
                if buf.len() < 12 {
                    return Err(Error::ProtocolDecode {
                        protocol: "ITCH50",
                        reason: String::from("SystemEvent ('S') requires 12 bytes"),
                    });
                }
                Ok(Self::SystemEvent {
                    header,
                    event_code: buf[11],
                })
            }
            ItchMessageType::AddOrder | ItchMessageType::AddOrderMpid => {
                let need = if header.msg_type == ItchMessageType::AddOrderMpid {
                    40
                } else {
                    36
                };
                if buf.len() < need {
                    return Err(Error::ProtocolDecode {
                        protocol: "ITCH50",
                        reason: String::from("truncated AddOrder ('A'/'F') message"),
                    });
                }
                let order_ref = VenueOrderId(read_be_u64(&buf[11..19]));
                let side = decode_side(buf[19])?;
                let shares = read_be_u32(&buf[20..24]);
                let mut stock_ascii = [0_u8; 8];
                stock_ascii.copy_from_slice(&buf[24..32]);
                let price_raw_1e4 = read_be_u32(&buf[32..36]);
                let mpid = if need == 40 {
                    let mut m = [0_u8; 4];
                    m.copy_from_slice(&buf[36..40]);
                    Some(m)
                } else {
                    None
                };
                Ok(Self::AddOrder(ItchAddOrder {
                    header,
                    order_ref,
                    side,
                    shares,
                    stock_ascii,
                    price_raw_1e4,
                    mpid,
                }))
            }
            ItchMessageType::OrderExecuted => {
                if buf.len() < 31 {
                    return Err(Error::ProtocolDecode {
                        protocol: "ITCH50",
                        reason: String::from("OrderExecuted ('E') requires 31 bytes"),
                    });
                }
                Ok(Self::OrderExecuted(ItchOrderExecuted {
                    header,
                    order_ref: VenueOrderId(read_be_u64(&buf[11..19])),
                    executed_shares: read_be_u32(&buf[19..23]),
                    match_number: read_be_u64(&buf[23..31]),
                }))
            }
            ItchMessageType::OrderCancel => {
                if buf.len() < 23 {
                    return Err(Error::ProtocolDecode {
                        protocol: "ITCH50",
                        reason: String::from("OrderCancel ('X') requires 23 bytes"),
                    });
                }
                Ok(Self::OrderCancel(ItchOrderCancel {
                    header,
                    order_ref: VenueOrderId(read_be_u64(&buf[11..19])),
                    canceled_shares: read_be_u32(&buf[19..23]),
                }))
            }
            ItchMessageType::OrderDelete => {
                if buf.len() < 19 {
                    return Err(Error::ProtocolDecode {
                        protocol: "ITCH50",
                        reason: String::from("OrderDelete ('D') requires 19 bytes"),
                    });
                }
                Ok(Self::OrderDelete(ItchOrderDelete {
                    header,
                    order_ref: VenueOrderId(read_be_u64(&buf[11..19])),
                }))
            }
            ItchMessageType::OrderReplace => {
                if buf.len() < 35 {
                    return Err(Error::ProtocolDecode {
                        protocol: "ITCH50",
                        reason: String::from("OrderReplace ('U') requires 35 bytes"),
                    });
                }
                Ok(Self::OrderReplace(ItchOrderReplace {
                    header,
                    original_order_ref: VenueOrderId(read_be_u64(&buf[11..19])),
                    new_order_ref: VenueOrderId(read_be_u64(&buf[19..27])),
                    shares: read_be_u32(&buf[27..31]),
                    price_raw_1e4: read_be_u32(&buf[31..35]),
                }))
            }
            ItchMessageType::Other(_) => Ok(Self::Unhandled(header)),
        }
    }

    /// Normalizes order-book ITCH messages into a canonical [`BookEvent`] scaled by `tick_divisor`
    /// (`100` converts ITCH `$0.0001` units into `$0.01` penny ticks; `1` keeps sub-penny `$0.0001`).
    #[must_use]
    pub fn to_book_event(
        &self,
        symbol: SymbolId,
        tick_divisor: u32,
        ts_wire: UnixNanos,
        ts_local: UnixNanos,
    ) -> Option<BookEvent> {
        let div = i64::from(tick_divisor.max(1));
        match *self {
            Self::AddOrder(add) => Some(BookEvent::AddOrder {
                symbol,
                order_id: add.order_ref,
                side: add.side,
                price: PriceTicks(i64::from(add.price_raw_1e4) / div),
                qty: LotQty(i64::from(add.shares)),
                timestamps: EventTimestamps {
                    ts_event: add.header.timestamp_ns,
                    ts_wire,
                    ts_local,
                },
            }),
            Self::OrderCancel(c) => Some(BookEvent::CancelOrder {
                symbol,
                order_id: c.order_ref,
                canceled_qty: LotQty(i64::from(c.canceled_shares)),
                timestamps: EventTimestamps {
                    ts_event: c.header.timestamp_ns,
                    ts_wire,
                    ts_local,
                },
            }),
            Self::OrderDelete(d) => Some(BookEvent::CancelOrder {
                symbol,
                order_id: d.order_ref,
                canceled_qty: LotQty(i64::MAX),
                timestamps: EventTimestamps {
                    ts_event: d.header.timestamp_ns,
                    ts_wire,
                    ts_local,
                },
            }),
            Self::OrderExecuted(ex) => Some(BookEvent::ExecuteOrder {
                symbol,
                maker_order_id: ex.order_ref,
                aggressor_side: Side::Buy,
                price: PriceTicks::ZERO,
                qty: LotQty(i64::from(ex.executed_shares)),
                timestamps: EventTimestamps {
                    ts_event: ex.header.timestamp_ns,
                    ts_wire,
                    ts_local,
                },
            }),
            Self::SystemEvent { .. } | Self::OrderReplace(_) | Self::Unhandled(_) => None,
        }
    }
}
