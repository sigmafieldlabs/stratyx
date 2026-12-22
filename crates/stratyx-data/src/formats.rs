//! Multi-issue validated CSV codecs and compact `Databento DBN` (`MBO`) binary tick records (`DA03`).
//!
//! CSV parsers collect **every** row and column error into a single [`ValidationReport`]
//! (`rows[2].price`, `rows[4].known_at_ns`) rather than stopping at the first bad cell.

use serde::{Deserialize, Serialize};
use stratyx_book::BookEvent;
use stratyx_core::{
    Error, EventTimestamps, LotQty, PriceTicks, Result, Side, SymbolId, UnixNanos,
    ValidationReport, VenueOrderId,
};

use crate::bars::Bar;
use crate::fundamental::FundamentalPoint;

fn parse_side_cell(raw: &str) -> Option<Side> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "buy" | "b" | "bid" | "1" => Some(Side::Buy),
        "sell" | "s" | "ask" | "2" | "-1" => Some(Side::Sell),
        _ => None,
    }
}

/// Parses OHLCV bars from CSV (`symbol,open_ns,close_ns,open,high,low,close,volume[,signed_volume,trade_count]`).
///
/// Prices are expressed in integer `PriceTicks` (or human decimal scaled by `price_scale`, e.g. `100.0`
/// for penny ticks when decimals appear). Collects all cell validation errors into [`ValidationReport`].
///
/// # Errors
///
/// Returns [`Error::Validation`] if header or any row contains invalid values.
pub fn parse_bars_csv(csv_text: &str, price_scale: f64) -> Result<Vec<Bar>> {
    if !(price_scale > 0.0 && price_scale.is_finite()) {
        return Err(Error::invalid("price_scale", "must be finite and > 0"));
    }
    let mut reader = csv::ReaderBuilder::new()
        .trim(csv::Trim::All)
        .flexible(true)
        .from_reader(csv_text.as_bytes());
    let mut report = ValidationReport::new();
    let mut bars = Vec::new();

    for (row_idx, rec_res) in reader.records().enumerate() {
        let rec = match rec_res {
            Ok(r) => r,
            Err(e) => {
                report.push(format!("rows[{row_idx}]"), e.to_string());
                continue;
            }
        };
        if rec.len() < 8 {
            report.push(
                format!("rows[{row_idx}]"),
                "expected at least 8 columns: symbol,open_ns,close_ns,open,high,low,close,volume",
            );
            continue;
        }
        let sym = match SymbolId::new(&rec[0]) {
            Ok(s) => s,
            Err(_) => {
                report.push(
                    format!("rows[{row_idx}].symbol"),
                    "invalid 1..=8 ASCII symbol",
                );
                continue;
            }
        };
        let open_ns = match rec[1].parse::<u64>() {
            Ok(v) => UnixNanos(v),
            Err(_) => {
                report.push(
                    format!("rows[{row_idx}].open_ns"),
                    "expected u64 nanoseconds",
                );
                continue;
            }
        };
        let close_ns = match rec[2].parse::<u64>() {
            Ok(v) if v >= open_ns.0 => UnixNanos(v),
            _ => {
                report.push(
                    format!("rows[{row_idx}].close_ns"),
                    "expected u64 nanoseconds >= open_ns",
                );
                continue;
            }
        };

        let mut px = [0_i64; 4];
        let names = ["open", "high", "low", "close"];
        let mut row_ok = true;
        for col in 0..4 {
            match rec[3 + col].parse::<f64>() {
                Ok(v) if v.is_finite() && v > 0.0 => {
                    px[col] = libm::round(v * price_scale) as i64;
                }
                _ => {
                    report.push(
                        format!("rows[{row_idx}].{}", names[col]),
                        "expected finite positive price",
                    );
                    row_ok = false;
                }
            }
        }
        let volume = match rec[7].parse::<i64>() {
            Ok(v) if v >= 0 => LotQty(v),
            _ => {
                report.push(
                    format!("rows[{row_idx}].volume"),
                    "expected non-negative integer volume",
                );
                row_ok = false;
                LotQty::ZERO
            }
        };
        let signed_volume = if rec.len() > 8 && !rec[8].is_empty() {
            match rec[8].parse::<i64>() {
                Ok(v) => LotQty(v),
                Err(_) => {
                    report.push(
                        format!("rows[{row_idx}].signed_volume"),
                        "expected signed integer lots",
                    );
                    row_ok = false;
                    LotQty::ZERO
                }
            }
        } else {
            LotQty::ZERO
        };
        let trade_count = if rec.len() > 9 && !rec[9].is_empty() {
            rec[9].parse::<u32>().unwrap_or(1)
        } else {
            1
        };

        if row_ok {
            if px[1] < px[0].max(px[3]) || px[2] > px[0].min(px[3]) {
                report.push(
                    format!("rows[{row_idx}].high_low"),
                    "OHLC invariant violated (requires low <= open,close <= high)",
                );
                continue;
            }
            let mid_approx = (px[0] + px[1] + px[2] + px[3]) / 4;
            bars.push(Bar {
                symbol: sym,
                open_ns,
                close_ns,
                open: PriceTicks(px[0]),
                high: PriceTicks(px[1]),
                low: PriceTicks(px[2]),
                close: PriceTicks(px[3]),
                volume,
                signed_volume,
                tick_lot_notional: i128::from(mid_approx).saturating_mul(i128::from(volume.0)),
                trade_count,
            });
        }
    }

    report.into_result()?;
    if bars.is_empty() {
        return Err(Error::invalid("bars_csv", "CSV contained zero bar rows"));
    }
    Ok(bars)
}

/// Parses normalized L3 [`BookEvent`] streams from CSV (`ts_ns,action,symbol,order_id,side,price,qty`).
///
/// Supported actions: `add`, `cancel`, `execute`, `update_level`, `clear`.
///
/// # Errors
///
/// Returns [`Error::Validation`] listing every malformed row/field path simultaneously.
pub fn parse_l3_events_csv(csv_text: &str, price_scale: f64) -> Result<Vec<BookEvent>> {
    if !(price_scale > 0.0 && price_scale.is_finite()) {
        return Err(Error::invalid("price_scale", "must be finite and > 0"));
    }
    let mut reader = csv::ReaderBuilder::new()
        .trim(csv::Trim::All)
        .flexible(true)
        .from_reader(csv_text.as_bytes());
    let mut report = ValidationReport::new();
    let mut events = Vec::new();

    for (row_idx, rec_res) in reader.records().enumerate() {
        let rec = match rec_res {
            Ok(r) => r,
            Err(e) => {
                report.push(format!("rows[{row_idx}]"), e.to_string());
                continue;
            }
        };
        if rec.len() < 7 {
            report.push(
                format!("rows[{row_idx}]"),
                "expected 7 columns: ts_ns,action,symbol,order_id,side,price,qty",
            );
            continue;
        }
        let ts = match rec[0].parse::<u64>() {
            Ok(v) => UnixNanos(v),
            Err(_) => {
                report.push(format!("rows[{row_idx}].ts_ns"), "expected u64 nanoseconds");
                continue;
            }
        };
        let action = rec[1].to_ascii_lowercase();
        let sym = match SymbolId::new(&rec[2]) {
            Ok(s) => s,
            Err(_) => {
                report.push(format!("rows[{row_idx}].symbol"), "invalid ASCII symbol");
                continue;
            }
        };
        if action == "clear" {
            events.push(BookEvent::Clear { symbol: sym });
            continue;
        }
        let order_id = match rec[3].parse::<u64>() {
            Ok(id) => VenueOrderId(id),
            Err(_) => {
                report.push(format!("rows[{row_idx}].order_id"), "expected u64 order_id");
                continue;
            }
        };
        let Some(side) = parse_side_cell(&rec[4]) else {
            report.push(format!("rows[{row_idx}].side"), "expected Buy/Sell");
            continue;
        };
        let price = match rec[5].parse::<f64>() {
            Ok(v) if v.is_finite() && v >= 0.0 => PriceTicks(libm::round(v * price_scale) as i64),
            _ => {
                report.push(
                    format!("rows[{row_idx}].price"),
                    "expected finite price >= 0",
                );
                continue;
            }
        };
        let qty = match rec[6].parse::<i64>() {
            Ok(q) if q >= 0 => LotQty(q),
            _ => {
                report.push(format!("rows[{row_idx}].qty"), "expected integer qty >= 0");
                continue;
            }
        };
        let timestamps = EventTimestamps {
            ts_event: ts,
            ts_wire: ts,
            ts_local: ts,
        };
        match action.as_str() {
            "add" => events.push(BookEvent::AddOrder {
                symbol: sym,
                order_id,
                side,
                price,
                qty,
                timestamps,
            }),
            "cancel" => events.push(BookEvent::CancelOrder {
                symbol: sym,
                order_id,
                canceled_qty: qty,
                timestamps,
            }),
            "execute" => events.push(BookEvent::ExecuteOrder {
                symbol: sym,
                maker_order_id: order_id,
                aggressor_side: side,
                price,
                qty,
                timestamps,
            }),
            "update_level" => events.push(BookEvent::UpdateLevel {
                symbol: sym,
                side,
                price,
                total_qty: qty,
                order_count: 1,
                timestamps,
            }),
            _ => report.push(
                format!("rows[{row_idx}].action"),
                "unknown action (expected add, cancel, execute, update_level, clear)",
            ),
        }
    }

    report.into_result()?;
    Ok(events)
}

/// Parses point-in-time [`FundamentalPoint`] rows (`symbol,period_end_ns,known_at_ns,metric,value`).
///
/// # Errors
///
/// Returns [`Error::Validation`] accumulating all row/look-ahead errors.
pub fn parse_fundamentals_csv(csv_text: &str) -> Result<Vec<FundamentalPoint>> {
    let mut reader = csv::ReaderBuilder::new()
        .trim(csv::Trim::All)
        .from_reader(csv_text.as_bytes());
    let mut report = ValidationReport::new();
    let mut points = Vec::new();

    for (row_idx, rec_res) in reader.records().enumerate() {
        let rec = match rec_res {
            Ok(r) => r,
            Err(e) => {
                report.push(format!("rows[{row_idx}]"), e.to_string());
                continue;
            }
        };
        if rec.len() < 5 {
            report.push(
                format!("rows[{row_idx}]"),
                "expected 5 columns: symbol,period_end_ns,known_at_ns,metric,value",
            );
            continue;
        }
        let Ok(sym) = SymbolId::new(&rec[0]) else {
            report.push(format!("rows[{row_idx}].symbol"), "invalid symbol");
            continue;
        };
        let Ok(p_end) = rec[1].parse::<u64>() else {
            report.push(format!("rows[{row_idx}].period_end_ns"), "expected u64");
            continue;
        };
        let Ok(known) = rec[2].parse::<u64>() else {
            report.push(format!("rows[{row_idx}].known_at_ns"), "expected u64");
            continue;
        };
        let Ok(val) = rec[4].parse::<f64>() else {
            report.push(format!("rows[{row_idx}].value"), "expected f64");
            continue;
        };
        match FundamentalPoint::new(sym, UnixNanos(p_end), UnixNanos(known), &rec[3], val) {
            Ok(pt) => points.push(pt),
            Err(Error::Validation(sub)) => {
                for issue in sub.issues {
                    report.push(format!("rows[{row_idx}].{}", issue.path), issue.message);
                }
            }
            Err(other) => report.push(format!("rows[{row_idx}]"), other.to_string()),
        }
    }

    report.into_result()?;
    Ok(points)
}

/// Post-trade execution fill record parsed for standalone TCA & venue scorecard audits.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct FillRecordRow {
    /// Execution timestamp in nanoseconds.
    pub fill_ns: UnixNanos,
    /// Venue slug (`"NASDAQ"`, `"EDGX_INV"`, `"IEX_DARK"`).
    pub venue: String,
    /// Traded symbol.
    pub symbol: SymbolId,
    /// Order side.
    pub side: Side,
    /// Executed quantity.
    pub qty: f64,
    /// Executed trade price.
    pub fill_price: f64,
    /// Simultaneous market mid-price at fill.
    pub mid_at_fill: f64,
    /// Market mid-price `+1s` after fill (adverse-selection markout anchor).
    pub mid_plus_1s: f64,
    /// Explicit fee (`> 0`) or maker/inverted rebate (`< 0`) in quote currency.
    pub fee_cash: f64,
}

/// Parses post-trade execution fills from CSV (`fill_ns,venue,symbol,side,qty,fill_price,mid_at_fill,mid_plus_1s,fee_cash`).
///
/// # Errors
///
/// Returns [`Error::Validation`] listing all invalid rows.
pub fn parse_fills_csv(csv_text: &str) -> Result<Vec<FillRecordRow>> {
    let mut reader = csv::ReaderBuilder::new()
        .trim(csv::Trim::All)
        .from_reader(csv_text.as_bytes());
    let mut report = ValidationReport::new();
    let mut rows = Vec::new();

    for (row_idx, rec_res) in reader.records().enumerate() {
        let rec = match rec_res {
            Ok(r) => r,
            Err(e) => {
                report.push(format!("rows[{row_idx}]"), e.to_string());
                continue;
            }
        };
        if rec.len() < 9 {
            report.push(
                format!("rows[{row_idx}]"),
                "expected 9 columns: fill_ns,venue,symbol,side,qty,fill_price,mid_at_fill,mid_plus_1s,fee_cash",
            );
            continue;
        }
        let Ok(ts) = rec[0].parse::<u64>() else {
            report.push(format!("rows[{row_idx}].fill_ns"), "expected u64");
            continue;
        };
        let venue = rec[1].to_owned();
        let Ok(symbol) = SymbolId::new(&rec[2]) else {
            report.push(format!("rows[{row_idx}].symbol"), "invalid symbol");
            continue;
        };
        let Some(side) = parse_side_cell(&rec[3]) else {
            report.push(format!("rows[{row_idx}].side"), "expected Buy/Sell");
            continue;
        };
        let Ok(qty) = rec[4].parse::<f64>() else {
            report.push(format!("rows[{row_idx}].qty"), "expected positive number");
            continue;
        };
        let Ok(fill_price) = rec[5].parse::<f64>() else {
            report.push(format!("rows[{row_idx}].fill_price"), "expected number");
            continue;
        };
        let Ok(mid_at_fill) = rec[6].parse::<f64>() else {
            report.push(format!("rows[{row_idx}].mid_at_fill"), "expected number");
            continue;
        };
        let Ok(mid_plus_1s) = rec[7].parse::<f64>() else {
            report.push(format!("rows[{row_idx}].mid_plus_1s"), "expected number");
            continue;
        };
        let Ok(fee_cash) = rec[8].parse::<f64>() else {
            report.push(format!("rows[{row_idx}].fee_cash"), "expected number");
            continue;
        };
        if qty <= 0.0 || fill_price <= 0.0 || mid_at_fill <= 0.0 || mid_plus_1s <= 0.0 {
            report.push(
                format!("rows[{row_idx}].values"),
                "qty and prices must be > 0",
            );
            continue;
        }
        rows.push(FillRecordRow {
            fill_ns: UnixNanos(ts),
            venue,
            symbol,
            side,
            qty,
            fill_price,
            mid_at_fill,
            mid_plus_1s,
            fee_cash,
        });
    }

    report.into_result()?;
    Ok(rows)
}

/// Fixed byte width of a compact `Databento DBN` Market-By-Order (`MBO`) binary record (`48` bytes).
pub const DBN_MBO_RECORD_LEN: usize = 48;

/// `Databento DBN` MBO action code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DbnAction {
    /// `'A'` Add order.
    Add,
    /// `'C'` Cancel order.
    Cancel,
    /// `'M'` Modify order.
    Modify,
    /// `'R'` Clear book.
    Clear,
    /// `'T'` / `'F'` Trade / Fill execution.
    TradeOrFill,
}

impl DbnAction {
    const fn as_byte(self) -> u8 {
        match self {
            Self::Add => b'A',
            Self::Cancel => b'C',
            Self::Modify => b'M',
            Self::Clear => b'R',
            Self::TradeOrFill => b'F',
        }
    }

    fn from_byte(b: u8) -> Result<Self> {
        match b {
            b'A' => Ok(Self::Add),
            b'C' => Ok(Self::Cancel),
            b'M' => Ok(Self::Modify),
            b'R' => Ok(Self::Clear),
            b'T' | b'F' => Ok(Self::TradeOrFill),
            _ => Err(Error::ProtocolDecode {
                protocol: "DBN_MBO",
                reason: String::from("invalid DBN MBO action byte"),
            }),
        }
    }
}

/// Zero-copy 48-byte little-endian `Databento DBN` Market-By-Order (`MBO`) binary record (`DA03`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DbnMboRecord {
    /// Matching-engine event timestamp (`ns`).
    pub ts_event: UnixNanos,
    /// Capture-gateway receive timestamp (`ns`).
    pub ts_recv: UnixNanos,
    /// Venue order identifier.
    pub order_id: VenueOrderId,
    /// Fixed-point $10^{-9}$ price (`UNDEF_PRICE = i64::MAX`).
    pub price_1e9: i64,
    /// Order or fill quantity in lots.
    pub size: u32,
    /// Instrument numeric ID.
    pub instrument_id: u32,
    /// Order action (`Add`, `Cancel`, `Modify`, `Clear`, `TradeOrFill`).
    pub action: DbnAction,
    /// Side (`Buy` or `Sell`).
    pub side: Side,
}

impl DbnMboRecord {
    /// Encodes the record into a 48-byte little-endian array (`0` allocations).
    #[must_use]
    pub fn encode(&self) -> [u8; DBN_MBO_RECORD_LEN] {
        let mut out = [0_u8; DBN_MBO_RECORD_LEN];
        out[0..8].copy_from_slice(&self.ts_event.0.to_le_bytes());
        out[8..16].copy_from_slice(&self.ts_recv.0.to_le_bytes());
        out[16..24].copy_from_slice(&self.order_id.0.to_le_bytes());
        out[24..32].copy_from_slice(&self.price_1e9.to_le_bytes());
        out[32..36].copy_from_slice(&self.size.to_le_bytes());
        out[36..40].copy_from_slice(&self.instrument_id.to_le_bytes());
        out[40] = self.action.as_byte();
        out[41] = match self.side {
            Side::Buy => b'B',
            Side::Sell => b'A',
        };
        out
    }

    /// Decodes a 48-byte little-endian `DBN MBO` record slice.
    ///
    /// # Errors
    ///
    /// Returns [`Error::ProtocolDecode`] if `buf.len() < 48` or action/side bytes are invalid.
    pub fn decode(buf: &[u8]) -> Result<Self> {
        if buf.len() < DBN_MBO_RECORD_LEN {
            return Err(Error::ProtocolDecode {
                protocol: "DBN_MBO",
                reason: String::from("DBN MBO record requires 48 bytes"),
            });
        }
        let ts_event = UnixNanos(u64::from_le_bytes([
            buf[0], buf[1], buf[2], buf[3], buf[4], buf[5], buf[6], buf[7],
        ]));
        let ts_recv = UnixNanos(u64::from_le_bytes([
            buf[8], buf[9], buf[10], buf[11], buf[12], buf[13], buf[14], buf[15],
        ]));
        let order_id = VenueOrderId(u64::from_le_bytes([
            buf[16], buf[17], buf[18], buf[19], buf[20], buf[21], buf[22], buf[23],
        ]));
        let price_1e9 = i64::from_le_bytes([
            buf[24], buf[25], buf[26], buf[27], buf[28], buf[29], buf[30], buf[31],
        ]);
        let size = u32::from_le_bytes([buf[32], buf[33], buf[34], buf[35]]);
        let instrument_id = u32::from_le_bytes([buf[36], buf[37], buf[38], buf[39]]);
        let action = DbnAction::from_byte(buf[40])?;
        let side = match buf[41] {
            b'B' => Side::Buy,
            b'A' | b'S' => Side::Sell,
            _ => {
                return Err(Error::ProtocolDecode {
                    protocol: "DBN_MBO",
                    reason: String::from("invalid DBN side byte"),
                });
            }
        };
        Ok(Self {
            ts_event,
            ts_recv,
            order_id,
            price_1e9,
            size,
            instrument_id,
            action,
            side,
        })
    }

    /// Normalizes this `DBN MBO` record into a canonical [`BookEvent`] using `tick_1e9`.
    #[must_use]
    pub fn to_book_event(&self, symbol: SymbolId, tick_1e9: i64) -> Option<BookEvent> {
        let div = tick_1e9.max(1);
        let timestamps = EventTimestamps {
            ts_event: self.ts_event,
            ts_wire: self.ts_recv,
            ts_local: self.ts_recv,
        };
        match self.action {
            DbnAction::Add => Some(BookEvent::AddOrder {
                symbol,
                order_id: self.order_id,
                side: self.side,
                price: PriceTicks(self.price_1e9 / div),
                qty: LotQty(i64::from(self.size)),
                timestamps,
            }),
            DbnAction::Cancel => Some(BookEvent::CancelOrder {
                symbol,
                order_id: self.order_id,
                canceled_qty: LotQty(i64::from(self.size)),
                timestamps,
            }),
            DbnAction::TradeOrFill => Some(BookEvent::ExecuteOrder {
                symbol,
                maker_order_id: self.order_id,
                aggressor_side: self.side.opposite(),
                price: PriceTicks(self.price_1e9 / div),
                qty: LotQty(i64::from(self.size)),
                timestamps,
            }),
            DbnAction::Clear => Some(BookEvent::Clear { symbol }),
            DbnAction::Modify => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use stratyx_core::{
        Error, LotQty, PriceTicks, Result, Side, SymbolId, UnixNanos, VenueOrderId,
    };

    use crate::{
        BarSpec, CorporateAction, DatedFuturesBar, DbnAction, DbnMboRecord, FundamentalPoint,
        FundamentalTimeline, RollMethod, TradeTick, adjust_bars_backward, parse_bars_csv,
        parse_l3_events_csv, resample_trades, stitch_continuous_futures,
    };

    #[test]
    fn imbalance_and_run_bars_pit_timeline_splits_and_futures_rolls_work() -> Result<()> {
        let sym = SymbolId::new("NVDA")?;
        let trades = [
            TradeTick {
                timestamp_ns: UnixNanos(1),
                price: PriceTicks(10_000),
                qty: LotQty(50),
                aggressor_side: Side::Buy,
            },
            TradeTick {
                timestamp_ns: UnixNanos(2),
                price: PriceTicks(10_010),
                qty: LotQty(60),
                aggressor_side: Side::Buy,
            },
            TradeTick {
                timestamp_ns: UnixNanos(3),
                price: PriceTicks(10_020),
                qty: LotQty(70),
                aggressor_side: Side::Buy,
            },
        ];
        let run_bars = resample_trades(
            sym,
            &trades,
            BarSpec::VolumeRun {
                run_lots_threshold: LotQty(100),
            },
            false,
        );
        assert_eq!(run_bars.len(), 1);
        assert_eq!(run_bars[0].volume, LotQty(110));

        // Corporate action 2-for-1 split after bar 0
        let all_bars = resample_trades(sym, &trades, BarSpec::Tick { trades_per_bar: 1 }, false);
        let adj = adjust_bars_backward(
            &all_bars,
            &[CorporateAction::Split {
                ex_date_ns: UnixNanos(2),
                numerator: 2,
                denominator: 1,
            }],
        )?;
        assert!((adj[0].close_ticks - 5_000.0).abs() < 1e-9);
        assert!((adj[0].adjusted_volume - 100.0).abs() < 1e-9);
        assert!((adj[1].close_ticks - 10_010.0).abs() < 1e-9);

        // PIT FundamentalTimeline restatement & look-ahead protection
        let mut pit = FundamentalTimeline::new();
        pit.insert(FundamentalPoint::new(
            sym,
            UnixNanos(100),
            UnixNanos(200),
            "eps",
            2.10,
        )?);
        pit.insert(FundamentalPoint::new(
            sym,
            UnixNanos(100),
            UnixNanos(400),
            "eps",
            2.05, // restated at t=400!
        )?);
        assert!(pit.query_as_of(sym, "eps", UnixNanos(150)).is_none());
        assert_eq!(
            pit.query_as_of(sym, "eps", UnixNanos(250)).map(|p| p.value),
            Some(2.10)
        );
        assert_eq!(
            pit.query_as_of(sym, "eps", UnixNanos(450)).map(|p| p.value),
            Some(2.05)
        );

        // Backward Panama futures stitch across +10.0 contango jump
        let h6 = SymbolId::new("ESH6")?;
        let m6 = SymbolId::new("ESM6")?;
        let stitched = stitch_continuous_futures(
            &[
                DatedFuturesBar {
                    contract_symbol: h6,
                    timestamp_ns: UnixNanos(10),
                    raw_close: 5_800.0,
                    roll_to_next: Some((m6, 5_815.0)),
                },
                DatedFuturesBar {
                    contract_symbol: m6,
                    timestamp_ns: UnixNanos(20),
                    raw_close: 5_825.0,
                    roll_to_next: None,
                },
            ],
            RollMethod::BackwardPanama,
        )?;
        assert!((stitched.adjusted_closes[0] - 5_815.0).abs() < 1e-9);
        assert!((stitched.adjusted_closes[1] - 5_825.0).abs() < 1e-9);
        assert_eq!(stitched.roll_events.len(), 1);
        Ok(())
    }

    #[test]
    fn csv_multi_issue_validation_and_dbn_mbo_roundtrip() -> Result<()> {
        let bad_csv = "symbol,open_ns,close_ns,open,high,low,close,volume\n\
                       TOO_LONG_SYMBOL,abc,10,100,105,95,102,50\n\
                       AAPL,10,20,100,90,110,102,-5\n";
        let err = parse_bars_csv(bad_csv, 100.0);
        assert!(err.is_err());
        if let Err(Error::Validation(rep)) = err {
            assert!(rep.issues.len() >= 2);
        }

        let l3_csv = "ts_ns,action,symbol,order_id,side,price,qty\n\
                      1000,add,AAPL,1,Buy,185.25,100\n\
                      2000,execute,AAPL,1,Sell,185.25,40\n";
        let evs = parse_l3_events_csv(l3_csv, 100.0)?;
        assert_eq!(evs.len(), 2);

        let dbn = DbnMboRecord {
            ts_event: UnixNanos(1_000),
            ts_recv: UnixNanos(1_020),
            order_id: VenueOrderId(77),
            price_1e9: 185_250_000_000,
            size: 100,
            instrument_id: 1,
            action: DbnAction::Add,
            side: Side::Buy,
        };
        let bytes = dbn.encode();
        let dec = DbnMboRecord::decode(&bytes)?;
        assert_eq!(dec, dbn);
        assert!(
            dec.to_book_event(SymbolId::new("AAPL")?, 10_000_000)
                .is_some()
        );
        Ok(())
    }
}
