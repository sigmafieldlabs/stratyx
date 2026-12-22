//! Multi-schema `Databento DBN` binary codecs (`MBO`, `MBP-1`/`TBBO`, `MBP-10`, `Trades`, `OHLCV`),
//! framed `.dbn` symbology header parser, and optional native `.dbn.zst` Zstandard frame codec (`U3`).

use serde::{Deserialize, Serialize};
use stratyx_book::BookEvent;
use stratyx_core::{Error, EventTimestamps, LotQty, PriceTicks, Result, Side, SymbolId, UnixNanos};

use crate::bars::{Bar, TradeTick};
use crate::formats::{DBN_MBO_RECORD_LEN, DbnAction, DbnMboRecord};

/// Magic prefix identifying a framed `Databento DBN` v2 container (`"DBN\x02"`).
pub const DBN_HEADER_MAGIC: [u8; 4] = [b'D', b'B', b'N', 2];
/// Standard Zstandard frame magic (`0xFD2FB528` little-endian `[0x28, 0xB5, 0x2F, 0xFD]`).
pub const ZSTD_FRAME_MAGIC: [u8; 4] = [0x28, 0xB5, 0x2F, 0xFD];
/// Fixed byte length of a [`DbnBidAskPair`] level (`32` bytes).
pub const DBN_BID_ASK_PAIR_LEN: usize = 32;
/// Fixed byte length of a [`DbnMbp1Record`] (`TBBO` / `MBP-1`, `72` bytes).
pub const DBN_MBP1_RECORD_LEN: usize = 72;
/// Fixed byte length of a [`DbnMbp10Record`] (`10`-level book snapshot, `360` bytes).
pub const DBN_MBP10_RECORD_LEN: usize = 360;
/// Fixed byte length of a [`DbnTradeRecord`] (`40` bytes).
pub const DBN_TRADE_RECORD_LEN: usize = 40;
/// Fixed byte length of a [`DbnOhlcvRecord`] (`56` bytes).
pub const DBN_OHLCV_RECORD_LEN: usize = 56;

/// Supported `Databento DBN` record schemas (`U3`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum DbnSchema {
    /// Market-By-Order (`L3` order-by-order).
    Mbo,
    /// Market-By-Price 1 (`L1` / `TBBO`).
    Mbp1,
    /// Market-By-Price 10 (`10`-level depth snapshot).
    Mbp10,
    /// Aggressor-tagged trade prints.
    Trades,
    /// 1-second OHLCV bars.
    Ohlcv1s,
    /// 1-minute OHLCV bars.
    Ohlcv1m,
    /// 1-hour OHLCV bars.
    Ohlcv1h,
    /// Daily OHLCV bars.
    Ohlcv1d,
}

impl DbnSchema {
    const fn to_u16(self) -> u16 {
        match self {
            Self::Mbo => 1,
            Self::Mbp1 => 2,
            Self::Mbp10 => 3,
            Self::Trades => 4,
            Self::Ohlcv1s => 5,
            Self::Ohlcv1m => 6,
            Self::Ohlcv1h => 7,
            Self::Ohlcv1d => 8,
        }
    }

    fn from_u16(code: u16) -> Result<Self> {
        match code {
            1 => Ok(Self::Mbo),
            2 => Ok(Self::Mbp1),
            3 => Ok(Self::Mbp10),
            4 => Ok(Self::Trades),
            5 => Ok(Self::Ohlcv1s),
            6 => Ok(Self::Ohlcv1m),
            7 => Ok(Self::Ohlcv1h),
            8 => Ok(Self::Ohlcv1d),
            _ => Err(Error::ProtocolDecode {
                protocol: "DBN_HEADER",
                reason: format!("unsupported DBN schema code {code}"),
            }),
        }
    }

    /// Bar width in nanoseconds for `Ohlcv*` schemas (`0` for tick schemas).
    #[must_use]
    pub const fn ohlcv_interval_ns(self) -> u64 {
        match self {
            Self::Ohlcv1s => 1_000_000_000,
            Self::Ohlcv1m => 60_000_000_000,
            Self::Ohlcv1h => 3_600_000_000_000,
            Self::Ohlcv1d => 86_400_000_000_000,
            Self::Mbo | Self::Mbp1 | Self::Mbp10 | Self::Trades => 0,
        }
    }
}

/// Framed `.dbn` container metadata header carrying dataset schema, time bounds, and
/// `instrument_id -> SymbolId` symbology table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct DbnMetadataHeader {
    /// Record schema stored in the payload body.
    pub schema: DbnSchema,
    /// Query start timestamp (`ns`).
    pub start_ns: UnixNanos,
    /// Query end timestamp (`ns`).
    pub end_ns: UnixNanos,
    /// Symbology mappings (`instrument_id -> SymbolId`).
    pub symbol_mappings: Vec<(u32, SymbolId)>,
}

impl DbnMetadataHeader {
    /// Encodes the `.dbn` metadata header into deterministic little-endian bytes.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let count = self.symbol_mappings.len() as u32;
        let mut out = Vec::with_capacity(28 + self.symbol_mappings.len() * 12);
        out.extend_from_slice(&DBN_HEADER_MAGIC);
        out.extend_from_slice(&self.schema.to_u16().to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes()); // reserved alignment pad
        out.extend_from_slice(&self.start_ns.0.to_le_bytes());
        out.extend_from_slice(&self.end_ns.0.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        for &(inst_id, sym) in &self.symbol_mappings {
            out.extend_from_slice(&inst_id.to_le_bytes());
            let (sym_bytes, _) = sym.decode_ascii();
            out.extend_from_slice(&sym_bytes);
        }
        out
    }

    /// Decodes a [`DbnMetadataHeader`] from the start of `buf`, returning `(header, bytes_consumed)`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::ProtocolDecode`] if magic bytes, truncated length, or symbols are invalid.
    pub fn decode(buf: &[u8]) -> Result<(Self, usize)> {
        if buf.len() < 28 || buf[0..4] != DBN_HEADER_MAGIC {
            return Err(Error::ProtocolDecode {
                protocol: "DBN_HEADER",
                reason: String::from("missing DBN\\x02 magic or truncated 28-byte header"),
            });
        }
        let schema = DbnSchema::from_u16(read_u16_le(buf, 4))?;
        let start_ns = UnixNanos(read_u64_le(buf, 8));
        let end_ns = UnixNanos(read_u64_le(buf, 16));
        let count = read_u32_le(buf, 24) as usize;
        let total_len = 28_usize.saturating_add(count.saturating_mul(12));
        if buf.len() < total_len {
            return Err(Error::ProtocolDecode {
                protocol: "DBN_HEADER",
                reason: String::from("truncated DBN symbology mapping table"),
            });
        }
        let mut symbol_mappings = Vec::with_capacity(count);
        for i in 0..count {
            let off = 28 + i * 12;
            let inst_id = read_u32_le(buf, off);
            let raw_sym = &buf[off + 4..off + 12];
            let end_nul = raw_sym.iter().position(|&b| b == 0).unwrap_or(8);
            let sym_str =
                core::str::from_utf8(&raw_sym[..end_nul]).map_err(|_| Error::ProtocolDecode {
                    protocol: "DBN_HEADER",
                    reason: String::from("non-UTF8 DBN symbol mapping"),
                })?;
            let sym = SymbolId::new(sym_str).map_err(|_| Error::ProtocolDecode {
                protocol: "DBN_HEADER",
                reason: String::from("invalid DBN SymbolId in header"),
            })?;
            symbol_mappings.push((inst_id, sym));
        }
        Ok((
            Self {
                schema,
                start_ns,
                end_ns,
                symbol_mappings,
            },
            total_len,
        ))
    }

    /// Resolves `instrument_id` to a mapped [`SymbolId`] (or falls back to `default_symbol`).
    #[must_use]
    pub fn resolve_symbol(&self, instrument_id: u32, default_symbol: SymbolId) -> SymbolId {
        self.symbol_mappings
            .iter()
            .find_map(|&(id, s)| (id == instrument_id).then_some(s))
            .unwrap_or(default_symbol)
    }
}

/// Paired bid/ask price, size, and order-count level inside `DBN MBP-1` and `MBP-10` records.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct DbnBidAskPair {
    /// Fixed-point $10^{-9}$ bid price.
    pub bid_px_1e9: i64,
    /// Fixed-point $10^{-9}$ ask price.
    pub ask_px_1e9: i64,
    /// Aggregate bid size in lots.
    pub bid_sz: u32,
    /// Aggregate ask size in lots.
    pub ask_sz: u32,
    /// Resting bid order count.
    pub bid_ct: u32,
    /// Resting ask order count.
    pub ask_ct: u32,
}

impl DbnBidAskPair {
    fn encode_into(&self, dst: &mut [u8]) {
        dst[0..8].copy_from_slice(&self.bid_px_1e9.to_le_bytes());
        dst[8..16].copy_from_slice(&self.ask_px_1e9.to_le_bytes());
        dst[16..20].copy_from_slice(&self.bid_sz.to_le_bytes());
        dst[20..24].copy_from_slice(&self.ask_sz.to_le_bytes());
        dst[24..28].copy_from_slice(&self.bid_ct.to_le_bytes());
        dst[28..32].copy_from_slice(&self.ask_ct.to_le_bytes());
    }

    fn decode_at(buf: &[u8], off: usize) -> Self {
        Self {
            bid_px_1e9: read_i64_le(buf, off),
            ask_px_1e9: read_i64_le(buf, off + 8),
            bid_sz: read_u32_le(buf, off + 16),
            ask_sz: read_u32_le(buf, off + 20),
            bid_ct: read_u32_le(buf, off + 24),
            ask_ct: read_u32_le(buf, off + 28),
        }
    }
}

/// `Databento DBN` Market-By-Price 1 (`MBP-1` / `TBBO`) binary record (`72` bytes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DbnMbp1Record {
    /// Matching-engine event timestamp (`ns`).
    pub ts_event: UnixNanos,
    /// Capture receive timestamp (`ns`).
    pub ts_recv: UnixNanos,
    /// Event price in $10^{-9}$ fixed-point units.
    pub price_1e9: i64,
    /// Event quantity in lots.
    pub size: u32,
    /// Numeric instrument identifier.
    pub instrument_id: u32,
    /// Event action.
    pub action: DbnAction,
    /// Event side.
    pub side: Side,
    /// Book level index (`0` = BBO).
    pub depth: u8,
    /// Top-of-book bid/ask snapshot immediately after the event.
    pub bbo: DbnBidAskPair,
}

impl DbnMbp1Record {
    /// Encodes the `MBP-1` record into 72 little-endian bytes.
    #[must_use]
    pub fn encode(&self) -> [u8; DBN_MBP1_RECORD_LEN] {
        let mut out = [0_u8; DBN_MBP1_RECORD_LEN];
        write_mbp_prefix(
            &mut out[..40],
            MbpPrefixInput {
                ts_event: self.ts_event,
                ts_recv: self.ts_recv,
                price_1e9: self.price_1e9,
                size: self.size,
                instrument_id: self.instrument_id,
                action: self.action,
                side: self.side,
                depth: self.depth,
            },
        );
        self.bbo.encode_into(&mut out[40..72]);
        out
    }

    /// Decodes a 72-byte `MBP-1` record slice.
    ///
    /// # Errors
    ///
    /// Returns [`Error::ProtocolDecode`] if `buf.len() < 72` or action/side bytes are invalid.
    pub fn decode(buf: &[u8]) -> Result<Self> {
        if buf.len() < DBN_MBP1_RECORD_LEN {
            return Err(Error::ProtocolDecode {
                protocol: "DBN_MBP1",
                reason: String::from("DBN MBP-1 record requires 72 bytes"),
            });
        }
        let p = decode_mbp_prefix(buf, "DBN_MBP1")?;
        Ok(Self {
            ts_event: p.ts_event,
            ts_recv: p.ts_recv,
            price_1e9: p.price_1e9,
            size: p.size,
            instrument_id: p.instrument_id,
            action: p.action,
            side: p.side,
            depth: p.depth,
            bbo: DbnBidAskPair::decode_at(buf, 40),
        })
    }

    /// Converts the BBO snapshot into `[Bid UpdateLevel, Ask UpdateLevel]` [`BookEvent`]s.
    #[must_use]
    pub fn to_top_of_book_events(&self, symbol: SymbolId, tick_1e9: i64) -> [BookEvent; 2] {
        let div = tick_1e9.max(1);
        let timestamps = EventTimestamps {
            ts_event: self.ts_event,
            ts_wire: self.ts_recv,
            ts_local: self.ts_recv,
        };
        [
            BookEvent::UpdateLevel {
                symbol,
                side: Side::Buy,
                price: PriceTicks(self.bbo.bid_px_1e9 / div),
                total_qty: LotQty(i64::from(self.bbo.bid_sz)),
                order_count: self.bbo.bid_ct,
                timestamps,
            },
            BookEvent::UpdateLevel {
                symbol,
                side: Side::Sell,
                price: PriceTicks(self.bbo.ask_px_1e9 / div),
                total_qty: LotQty(i64::from(self.bbo.ask_sz)),
                order_count: self.bbo.ask_ct,
                timestamps,
            },
        ]
    }
}

/// `Databento DBN` Market-By-Price 10 (`MBP-10`) 10-level depth record (`360` bytes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DbnMbp10Record {
    /// Matching-engine event timestamp (`ns`).
    pub ts_event: UnixNanos,
    /// Capture receive timestamp (`ns`).
    pub ts_recv: UnixNanos,
    /// Event price in $10^{-9}$ fixed-point units.
    pub price_1e9: i64,
    /// Event quantity in lots.
    pub size: u32,
    /// Numeric instrument identifier.
    pub instrument_id: u32,
    /// Event action.
    pub action: DbnAction,
    /// Event side.
    pub side: Side,
    /// Changed depth level (`0..10`).
    pub depth: u8,
    /// Top 10 bid/ask book levels (`levels[0]` = BBO).
    pub levels: [DbnBidAskPair; 10],
}

impl DbnMbp10Record {
    /// Encodes the `MBP-10` record into 360 little-endian bytes.
    #[must_use]
    pub fn encode(&self) -> [u8; DBN_MBP10_RECORD_LEN] {
        let mut out = [0_u8; DBN_MBP10_RECORD_LEN];
        write_mbp_prefix(
            &mut out[..40],
            MbpPrefixInput {
                ts_event: self.ts_event,
                ts_recv: self.ts_recv,
                price_1e9: self.price_1e9,
                size: self.size,
                instrument_id: self.instrument_id,
                action: self.action,
                side: self.side,
                depth: self.depth,
            },
        );
        for (lvl_idx, pair) in self.levels.iter().enumerate() {
            let off = 40 + lvl_idx * 32;
            pair.encode_into(&mut out[off..off + 32]);
        }
        out
    }

    /// Decodes a 360-byte `MBP-10` record slice.
    ///
    /// # Errors
    ///
    /// Returns [`Error::ProtocolDecode`] if `buf.len() < 360` or header fields are malformed.
    pub fn decode(buf: &[u8]) -> Result<Self> {
        if buf.len() < DBN_MBP10_RECORD_LEN {
            return Err(Error::ProtocolDecode {
                protocol: "DBN_MBP10",
                reason: String::from("DBN MBP-10 record requires 360 bytes"),
            });
        }
        let p = decode_mbp_prefix(buf, "DBN_MBP10")?;
        let mut levels = [DbnBidAskPair::default(); 10];
        for (lvl_idx, slot) in levels.iter_mut().enumerate() {
            *slot = DbnBidAskPair::decode_at(buf, 40 + lvl_idx * 32);
        }
        Ok(Self {
            ts_event: p.ts_event,
            ts_recv: p.ts_recv,
            price_1e9: p.price_1e9,
            size: p.size,
            instrument_id: p.instrument_id,
            action: p.action,
            side: p.side,
            depth: p.depth,
            levels,
        })
    }

    /// Expands populated levels into canonical [`BookEvent::UpdateLevel`] updates.
    #[must_use]
    pub fn to_book_events(&self, symbol: SymbolId, tick_1e9: i64) -> Vec<BookEvent> {
        let div = tick_1e9.max(1);
        let timestamps = EventTimestamps {
            ts_event: self.ts_event,
            ts_wire: self.ts_recv,
            ts_local: self.ts_recv,
        };
        let mut out = Vec::with_capacity(20);
        for lvl in &self.levels {
            if lvl.bid_px_1e9 > 0 {
                out.push(BookEvent::UpdateLevel {
                    symbol,
                    side: Side::Buy,
                    price: PriceTicks(lvl.bid_px_1e9 / div),
                    total_qty: LotQty(i64::from(lvl.bid_sz)),
                    order_count: lvl.bid_ct,
                    timestamps,
                });
            }
            if lvl.ask_px_1e9 > 0 {
                out.push(BookEvent::UpdateLevel {
                    symbol,
                    side: Side::Sell,
                    price: PriceTicks(lvl.ask_px_1e9 / div),
                    total_qty: LotQty(i64::from(lvl.ask_sz)),
                    order_count: lvl.ask_ct,
                    timestamps,
                });
            }
        }
        out
    }
}

/// `Databento DBN` Trade print record (`40` bytes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DbnTradeRecord {
    /// Matching-engine trade timestamp (`ns`).
    pub ts_event: UnixNanos,
    /// Capture receive timestamp (`ns`).
    pub ts_recv: UnixNanos,
    /// Trade price in $10^{-9}$ fixed-point units.
    pub price_1e9: i64,
    /// Trade size in lots.
    pub size: u32,
    /// Numeric instrument identifier.
    pub instrument_id: u32,
    /// Aggressor side.
    pub aggressor_side: Side,
}

impl DbnTradeRecord {
    /// Encodes the trade record into 40 little-endian bytes.
    #[must_use]
    pub fn encode(&self) -> [u8; DBN_TRADE_RECORD_LEN] {
        let mut out = [0_u8; DBN_TRADE_RECORD_LEN];
        write_mbp_prefix(
            &mut out,
            MbpPrefixInput {
                ts_event: self.ts_event,
                ts_recv: self.ts_recv,
                price_1e9: self.price_1e9,
                size: self.size,
                instrument_id: self.instrument_id,
                action: DbnAction::TradeOrFill,
                side: self.aggressor_side,
                depth: 0,
            },
        );
        out
    }

    /// Decodes a 40-byte `DBN Trades` record slice.
    ///
    /// # Errors
    ///
    /// Returns [`Error::ProtocolDecode`] if `buf.len() < 40` or side byte is invalid.
    pub fn decode(buf: &[u8]) -> Result<Self> {
        if buf.len() < DBN_TRADE_RECORD_LEN {
            return Err(Error::ProtocolDecode {
                protocol: "DBN_TRADES",
                reason: String::from("DBN Trade record requires 40 bytes"),
            });
        }
        let p = decode_mbp_prefix(buf, "DBN_TRADES")?;
        Ok(Self {
            ts_event: p.ts_event,
            ts_recv: p.ts_recv,
            price_1e9: p.price_1e9,
            size: p.size,
            instrument_id: p.instrument_id,
            aggressor_side: p.side,
        })
    }

    /// Converts into a canonical [`TradeTick`] scaled by `tick_1e9`.
    #[must_use]
    pub fn to_trade_tick(&self, tick_1e9: i64) -> TradeTick {
        let div = tick_1e9.max(1);
        TradeTick {
            timestamp_ns: self.ts_event,
            price: PriceTicks(self.price_1e9 / div),
            qty: LotQty(i64::from(self.size)),
            aggressor_side: self.aggressor_side,
        }
    }
}

/// `Databento DBN` OHLCV bar record (`56` bytes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DbnOhlcvRecord {
    /// Bar open timestamp (`ns`).
    pub ts_event: UnixNanos,
    /// Open price ($10^{-9}$).
    pub open_1e9: i64,
    /// High price ($10^{-9}$).
    pub high_1e9: i64,
    /// Low price ($10^{-9}$).
    pub low_1e9: i64,
    /// Close price ($10^{-9}$).
    pub close_1e9: i64,
    /// Volume in lots.
    pub volume: u64,
    /// Numeric instrument identifier.
    pub instrument_id: u32,
}

impl DbnOhlcvRecord {
    /// Encodes the OHLCV record into 56 little-endian bytes.
    #[must_use]
    pub fn encode(&self) -> [u8; DBN_OHLCV_RECORD_LEN] {
        let mut out = [0_u8; DBN_OHLCV_RECORD_LEN];
        out[0..8].copy_from_slice(&self.ts_event.0.to_le_bytes());
        out[8..16].copy_from_slice(&self.open_1e9.to_le_bytes());
        out[16..24].copy_from_slice(&self.high_1e9.to_le_bytes());
        out[24..32].copy_from_slice(&self.low_1e9.to_le_bytes());
        out[32..40].copy_from_slice(&self.close_1e9.to_le_bytes());
        out[40..48].copy_from_slice(&self.volume.to_le_bytes());
        out[48..52].copy_from_slice(&self.instrument_id.to_le_bytes());
        out
    }

    /// Decodes a 56-byte `DBN OHLCV` record slice.
    ///
    /// # Errors
    ///
    /// Returns [`Error::ProtocolDecode`] if `buf.len() < 56`.
    pub fn decode(buf: &[u8]) -> Result<Self> {
        if buf.len() < DBN_OHLCV_RECORD_LEN {
            return Err(Error::ProtocolDecode {
                protocol: "DBN_OHLCV",
                reason: String::from("DBN OHLCV record requires 56 bytes"),
            });
        }
        Ok(Self {
            ts_event: UnixNanos(read_u64_le(buf, 0)),
            open_1e9: read_i64_le(buf, 8),
            high_1e9: read_i64_le(buf, 16),
            low_1e9: read_i64_le(buf, 24),
            close_1e9: read_i64_le(buf, 32),
            volume: read_u64_le(buf, 40),
            instrument_id: read_u32_le(buf, 48),
        })
    }

    /// Converts into a canonical [`Bar`] scaled by `tick_1e9` with width `interval_ns`.
    #[must_use]
    pub fn to_bar(&self, symbol: SymbolId, interval_ns: u64, tick_1e9: i64) -> Bar {
        let div = tick_1e9.max(1);
        let open = PriceTicks(self.open_1e9 / div);
        let high = PriceTicks(self.high_1e9 / div);
        let low = PriceTicks(self.low_1e9 / div);
        let close = PriceTicks(self.close_1e9 / div);
        let vol_i64 = i64::try_from(self.volume).unwrap_or(i64::MAX);
        let avg_px = (open.0 + high.0 + low.0 + close.0) / 4;
        Bar {
            symbol,
            open_ns: self.ts_event,
            close_ns: self.ts_event.saturating_add_ns(interval_ns),
            open,
            high,
            low,
            close,
            volume: LotQty(vol_i64),
            signed_volume: LotQty::ZERO,
            tick_lot_notional: i128::from(avg_px).saturating_mul(i128::from(vol_i64)),
            trade_count: 1,
        }
    }
}

/// Normalized payload decoded from a framed `.dbn` or `.dbn.zst` stream.
#[derive(Debug, Clone, PartialEq)]
pub enum DbnDecodedPayload {
    /// Decoded order-book events (`MBO`, `MBP-1`, `MBP-10`).
    BookEvents(Vec<BookEvent>),
    /// Decoded `(SymbolId, TradeTick)` prints (`Trades`).
    Trades(Vec<(SymbolId, TradeTick)>),
    /// Decoded OHLCV [`Bar`]s (`Ohlcv1s` / `1m` / `1h` / `1d`).
    Bars(Vec<Bar>),
}

/// Compresses a framed `.dbn` buffer into `.dbn.zst` Zstandard format (`feature = "parquet"`).
///
/// # Errors
///
/// Returns [`Error::ProtocolDecode`] if Zstandard compression fails.
#[cfg(feature = "parquet")]
pub fn compress_dbn_zst(raw_dbn: &[u8], level: i32) -> Result<Vec<u8>> {
    zstd::stream::encode_all(raw_dbn, level).map_err(|e| Error::ProtocolDecode {
        protocol: "DBN_ZST",
        reason: e.to_string(),
    })
}

/// Decodes a framed `.dbn` (or Zstandard-compressed `.dbn.zst` when `feature = "parquet"` is active)
/// byte slice into `(DbnMetadataHeader, DbnDecodedPayload)`.
///
/// # Errors
///
/// Returns [`Error::ProtocolDecode`] if decompression, header parsing, or record framing fails.
pub fn decode_framed_dbn(
    raw_or_zst: &[u8],
    fallback_symbol: SymbolId,
    tick_1e9: i64,
) -> Result<(DbnMetadataHeader, DbnDecodedPayload)> {
    let decompressed_buf: Option<Vec<u8>> =
        if raw_or_zst.len() >= 4 && raw_or_zst[0..4] == ZSTD_FRAME_MAGIC {
            #[cfg(feature = "parquet")]
            {
                Some(
                    zstd::stream::decode_all(raw_or_zst).map_err(|e| Error::ProtocolDecode {
                        protocol: "DBN_ZST",
                        reason: format!("zstd DBN decode failed: {e}"),
                    })?,
                )
            }
            #[cfg(not(feature = "parquet"))]
            {
                return Err(Error::ProtocolDecode {
                    protocol: "DBN_ZST",
                    reason: String::from(
                        "enable `parquet` feature on stratyx-data to decode .dbn.zst streams",
                    ),
                });
            }
        } else {
            None
        };

    let bytes = decompressed_buf.as_deref().unwrap_or(raw_or_zst);
    let (header, body_offset) = DbnMetadataHeader::decode(bytes)?;
    let body = &bytes[body_offset..];

    let payload = match header.schema {
        DbnSchema::Mbo => {
            let chunks = body.as_chunks::<DBN_MBO_RECORD_LEN>().0;
            let mut evs = Vec::with_capacity(chunks.len());
            for chunk in chunks {
                let rec = DbnMboRecord::decode(chunk)?;
                let sym = header.resolve_symbol(rec.instrument_id, fallback_symbol);
                if let Some(ev) = rec.to_book_event(sym, tick_1e9) {
                    evs.push(ev);
                }
            }
            DbnDecodedPayload::BookEvents(evs)
        }
        DbnSchema::Mbp1 => {
            let chunks = body.as_chunks::<DBN_MBP1_RECORD_LEN>().0;
            let mut evs = Vec::with_capacity(chunks.len() * 2);
            for chunk in chunks {
                let rec = DbnMbp1Record::decode(chunk)?;
                let sym = header.resolve_symbol(rec.instrument_id, fallback_symbol);
                evs.extend_from_slice(&rec.to_top_of_book_events(sym, tick_1e9));
            }
            DbnDecodedPayload::BookEvents(evs)
        }
        DbnSchema::Mbp10 => {
            let chunks = body.as_chunks::<DBN_MBP10_RECORD_LEN>().0;
            let mut evs = Vec::with_capacity(chunks.len() * 20);
            for chunk in chunks {
                let rec = DbnMbp10Record::decode(chunk)?;
                let sym = header.resolve_symbol(rec.instrument_id, fallback_symbol);
                evs.extend(rec.to_book_events(sym, tick_1e9));
            }
            DbnDecodedPayload::BookEvents(evs)
        }
        DbnSchema::Trades => {
            let chunks = body.as_chunks::<DBN_TRADE_RECORD_LEN>().0;
            let mut trades = Vec::with_capacity(chunks.len());
            for chunk in chunks {
                let rec = DbnTradeRecord::decode(chunk)?;
                let sym = header.resolve_symbol(rec.instrument_id, fallback_symbol);
                trades.push((sym, rec.to_trade_tick(tick_1e9)));
            }
            DbnDecodedPayload::Trades(trades)
        }
        DbnSchema::Ohlcv1s | DbnSchema::Ohlcv1m | DbnSchema::Ohlcv1h | DbnSchema::Ohlcv1d => {
            let interval_ns = header.schema.ohlcv_interval_ns();
            let chunks = body.as_chunks::<DBN_OHLCV_RECORD_LEN>().0;
            let mut bars = Vec::with_capacity(chunks.len());
            for chunk in chunks {
                let rec = DbnOhlcvRecord::decode(chunk)?;
                let sym = header.resolve_symbol(rec.instrument_id, fallback_symbol);
                bars.push(rec.to_bar(sym, interval_ns, tick_1e9));
            }
            DbnDecodedPayload::Bars(bars)
        }
    };

    Ok((header, payload))
}

#[derive(Debug, Clone, Copy)]
struct MbpPrefixInput {
    ts_event: UnixNanos,
    ts_recv: UnixNanos,
    price_1e9: i64,
    size: u32,
    instrument_id: u32,
    action: DbnAction,
    side: Side,
    depth: u8,
}

fn write_mbp_prefix(dst: &mut [u8], p: MbpPrefixInput) {
    dst[0..8].copy_from_slice(&p.ts_event.0.to_le_bytes());
    dst[8..16].copy_from_slice(&p.ts_recv.0.to_le_bytes());
    dst[16..24].copy_from_slice(&p.price_1e9.to_le_bytes());
    dst[24..28].copy_from_slice(&p.size.to_le_bytes());
    dst[28..32].copy_from_slice(&p.instrument_id.to_le_bytes());
    dst[32] = match p.action {
        DbnAction::Add => b'A',
        DbnAction::Cancel => b'C',
        DbnAction::Modify => b'M',
        DbnAction::Clear => b'R',
        DbnAction::TradeOrFill => b'T',
    };
    dst[33] = match p.side {
        Side::Buy => b'B',
        Side::Sell => b'A',
    };
    dst[34] = p.depth;
}

fn decode_mbp_prefix(buf: &[u8], proto: &'static str) -> Result<MbpPrefixInput> {
    let ts_event = UnixNanos(read_u64_le(buf, 0));
    let ts_recv = UnixNanos(read_u64_le(buf, 8));
    let price_1e9 = read_i64_le(buf, 16);
    let size = read_u32_le(buf, 24);
    let instrument_id = read_u32_le(buf, 28);
    let action = match buf[32] {
        b'A' => DbnAction::Add,
        b'C' => DbnAction::Cancel,
        b'M' => DbnAction::Modify,
        b'R' => DbnAction::Clear,
        b'T' | b'F' => DbnAction::TradeOrFill,
        _ => {
            return Err(Error::ProtocolDecode {
                protocol: proto,
                reason: String::from("invalid DBN action byte"),
            });
        }
    };
    let side = match buf[33] {
        b'B' => Side::Buy,
        b'A' | b'S' => Side::Sell,
        _ => {
            return Err(Error::ProtocolDecode {
                protocol: proto,
                reason: String::from("invalid DBN side byte"),
            });
        }
    };
    let depth = buf[34];
    Ok(MbpPrefixInput {
        ts_event,
        ts_recv,
        price_1e9,
        size,
        instrument_id,
        action,
        side,
        depth,
    })
}

const fn read_u16_le(buf: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([buf[off], buf[off + 1]])
}

const fn read_u32_le(buf: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
}

const fn read_u64_le(buf: &[u8], off: usize) -> u64 {
    u64::from_le_bytes([
        buf[off],
        buf[off + 1],
        buf[off + 2],
        buf[off + 3],
        buf[off + 4],
        buf[off + 5],
        buf[off + 6],
        buf[off + 7],
    ])
}

const fn read_i64_le(buf: &[u8], off: usize) -> i64 {
    i64::from_le_bytes([
        buf[off],
        buf[off + 1],
        buf[off + 2],
        buf[off + 3],
        buf[off + 4],
        buf[off + 5],
        buf[off + 6],
        buf[off + 7],
    ])
}
