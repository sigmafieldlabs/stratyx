//! Zero-lookahead partitioned [`DataCatalog`] and $O(\log K)$ `k`-way min-heap causal event
//! stream merger (`U3`).
//!
//! Combines multi-venue order-book events, trade prints, bars (emitted strictly at `bar.close_ns`),
//! corporate actions (emitted at `ex_date_ns`), option-chain snapshots, and point-in-time
//! fundamentals (emitted strictly at `known_at_ns`, never `period_end_ns`!) into one deterministic
//! chronological replay stream.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use serde::{Deserialize, Serialize};
use stratyx_book::BookEvent;
use stratyx_core::{SymbolId, UnixNanos, VenueId};

use crate::bars::{Bar, TradeTick};
use crate::fundamental::{CorporateAction, FundamentalPoint};
use crate::options::OptionChainSnapshot;

/// Unified causal market, corporate-action, and point-in-time fundamental event yielded by
/// [`DataCatalog::stream_causal`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum CatalogEvent {
    /// Corporate split or dividend effective at `ex_date_ns` (delivered prior to market open ticks
    /// at the identical nanosecond).
    CorporateAction {
        /// Affected symbol.
        symbol: SymbolId,
        /// Split or cash-dividend action.
        action: CorporateAction,
    },
    /// Point-in-time fundamental filing delivered strictly at `point.known_at_ns` (`>= period_end_ns`).
    Fundamental(FundamentalPoint),
    /// Exchange order-book L1/L2/L3 event tagged with `venue`.
    Book {
        /// Originating venue.
        venue: VenueId,
        /// Normalized book event.
        event: BookEvent,
    },
    /// Aggressor-tagged trade print.
    Trade {
        /// Originating venue.
        venue: VenueId,
        /// Traded symbol.
        symbol: SymbolId,
        /// Trade tick print.
        tick: TradeTick,
    },
    /// Sealed OHLCV/imbalance/run bar delivered strictly at `bar.close_ns`.
    Bar(Bar),
    /// Synchronous option-chain snapshot delivered at `snapshot.timestamp_ns`.
    OptionChain(OptionChainSnapshot),
}

impl CatalogEvent {
    /// Causal visibility timestamp at which a strategy is permitted to observe this event without
    /// look-ahead bias.
    #[must_use]
    pub const fn visible_at_ns(&self) -> UnixNanos {
        match self {
            Self::CorporateAction { action, .. } => match *action {
                CorporateAction::Split { ex_date_ns, .. }
                | CorporateAction::CashDividendTicks { ex_date_ns, .. } => ex_date_ns,
            },
            Self::Fundamental(pt) => pt.known_at_ns,
            Self::Book { event, .. } => match *event {
                BookEvent::AddOrder { timestamps, .. }
                | BookEvent::CancelOrder { timestamps, .. }
                | BookEvent::ExecuteOrder { timestamps, .. }
                | BookEvent::UpdateLevel { timestamps, .. } => timestamps.ts_wire,
                BookEvent::Clear { .. } => UnixNanos::ZERO,
            },
            Self::Trade { tick, .. } => tick.timestamp_ns,
            Self::Bar(bar) => bar.close_ns,
            Self::OptionChain(snap) => snap.timestamp_ns,
        }
    }

    /// Associated [`SymbolId`] for symbol-filtered catalog queries.
    #[must_use]
    pub const fn symbol(&self) -> SymbolId {
        match self {
            Self::CorporateAction { symbol, .. } | Self::Trade { symbol, .. } => *symbol,
            Self::Fundamental(pt) => pt.symbol,
            Self::Book { event, .. } => match *event {
                BookEvent::AddOrder { symbol, .. }
                | BookEvent::CancelOrder { symbol, .. }
                | BookEvent::ExecuteOrder { symbol, .. }
                | BookEvent::UpdateLevel { symbol, .. }
                | BookEvent::Clear { symbol } => symbol,
            },
            Self::Bar(b) => b.symbol,
            Self::OptionChain(snap) => snap.underlying,
        }
    }

    const fn causal_tie_priority(&self) -> u8 {
        // At identical nanoseconds: CorporateActions (0) -> PIT Fundamentals (1) -> Book (2)
        // -> Trade (3) -> OptionChain (4) -> Sealed Bar (5).
        match self {
            Self::CorporateAction { .. } => 0,
            Self::Fundamental(_) => 1,
            Self::Book { .. } => 2,
            Self::Trade { .. } => 3,
            Self::OptionChain(_) => 4,
            Self::Bar(_) => 5,
        }
    }
}

/// Time-range and symbol-subset filter passed to [`DataCatalog::stream_causal`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CatalogQuery {
    /// Optional symbol whitelist (`None` streams all registered symbols).
    pub symbols: Option<Vec<SymbolId>>,
    /// Inclusive lower visibility timestamp bound (`None` = `0`).
    pub start_ns: Option<UnixNanos>,
    /// Inclusive upper visibility timestamp bound (`None` = `u64::MAX`).
    pub end_ns: Option<UnixNanos>,
}

impl CatalogQuery {
    fn matches_symbol(&self, sym: SymbolId) -> bool {
        self.symbols.as_ref().is_none_or(|list| list.contains(&sym))
    }

    fn lower_ns(&self) -> UnixNanos {
        self.start_ns.unwrap_or(UnixNanos::ZERO)
    }

    fn upper_ns(&self) -> UnixNanos {
        self.end_ns.unwrap_or(UnixNanos(u64::MAX))
    }
}

/// Partitioned multi-modal historical dataset catalog supporting lazy $O(\log K)$ `k`-way min-heap
/// causal replay (`U3`).
#[derive(Debug, Clone, Default)]
pub struct DataCatalog {
    partitions: Vec<Vec<CatalogEvent>>,
}

impl DataCatalog {
    /// Creates an empty [`DataCatalog`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of registered sorted stream partitions (`K`).
    #[must_use]
    pub fn partition_count(&self) -> usize {
        self.partitions.len()
    }

    fn push_sorted_partition(&mut self, mut events: Vec<CatalogEvent>) {
        if events.is_empty() {
            return;
        }
        events.sort_by(|a, b| {
            a.visible_at_ns()
                .cmp(&b.visible_at_ns())
                .then_with(|| a.causal_tie_priority().cmp(&b.causal_tie_priority()))
        });
        self.partitions.push(events);
    }

    /// Registers a partition of [`BookEvent`]s tagged with `venue`.
    pub fn register_book_events(&mut self, venue: VenueId, events: &[BookEvent]) {
        let part = events
            .iter()
            .cloned()
            .map(|event| CatalogEvent::Book { venue, event })
            .collect();
        self.push_sorted_partition(part);
    }

    /// Registers a partition of [`TradeTick`] prints for `(venue, symbol)`.
    pub fn register_trades(&mut self, venue: VenueId, symbol: SymbolId, trades: &[TradeTick]) {
        let part = trades
            .iter()
            .copied()
            .map(|tick| CatalogEvent::Trade {
                venue,
                symbol,
                tick,
            })
            .collect();
        self.push_sorted_partition(part);
    }

    /// Registers a partition of [`Bar`]s (streamed strictly at `bar.close_ns`).
    pub fn register_bars(&mut self, bars: &[Bar]) {
        let part = bars.iter().copied().map(CatalogEvent::Bar).collect();
        self.push_sorted_partition(part);
    }

    /// Registers a partition of [`FundamentalPoint`]s (streamed strictly at `point.known_at_ns`).
    pub fn register_fundamentals(&mut self, points: &[FundamentalPoint]) {
        let part = points
            .iter()
            .cloned()
            .map(CatalogEvent::Fundamental)
            .collect();
        self.push_sorted_partition(part);
    }

    /// Registers a partition of [`CorporateAction`]s for `symbol`.
    pub fn register_corporate_actions(&mut self, symbol: SymbolId, actions: &[CorporateAction]) {
        let part = actions
            .iter()
            .copied()
            .map(|action| CatalogEvent::CorporateAction { symbol, action })
            .collect();
        self.push_sorted_partition(part);
    }

    /// Registers a partition of [`OptionChainSnapshot`]s.
    pub fn register_option_chains(&mut self, snapshots: &[OptionChainSnapshot]) {
        let part = snapshots
            .iter()
            .cloned()
            .map(CatalogEvent::OptionChain)
            .collect();
        self.push_sorted_partition(part);
    }

    /// Opens a lazy $O(\log K)$ `k`-way min-heap causal iterator across all registered partitions
    /// matching `query`.
    #[must_use]
    pub fn stream_causal<'a>(&'a self, query: &'a CatalogQuery) -> CatalogCausalIter<'a> {
        let lo = query.lower_ns();
        let hi = query.upper_ns();
        let mut heap = BinaryHeap::with_capacity(self.partitions.len());

        for (part_id, part) in self.partitions.iter().enumerate() {
            let start_idx = part.partition_point(|ev| ev.visible_at_ns() < lo);
            if let Some(cursor) = next_matching_cursor(part, start_idx, hi, query) {
                let ev = &part[cursor];
                heap.push(Reverse(HeapCursor {
                    ts: ev.visible_at_ns(),
                    priority: ev.causal_tie_priority(),
                    part_id,
                    idx: cursor,
                }));
            }
        }

        CatalogCausalIter {
            partitions: &self.partitions,
            query,
            upper_ns: hi,
            heap,
        }
    }
}

fn next_matching_cursor(
    part: &[CatalogEvent],
    mut idx: usize,
    upper_ns: UnixNanos,
    query: &CatalogQuery,
) -> Option<usize> {
    while idx < part.len() {
        let ev = &part[idx];
        if ev.visible_at_ns() > upper_ns {
            return None;
        }
        if query.matches_symbol(ev.symbol()) {
            return Some(idx);
        }
        idx += 1;
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct HeapCursor {
    ts: UnixNanos,
    priority: u8,
    part_id: usize,
    idx: usize,
}

/// Lazy $O(\log K)$ `k`-way min-heap iterator over [`DataCatalog`] partitions.
#[derive(Debug)]
pub struct CatalogCausalIter<'a> {
    partitions: &'a [Vec<CatalogEvent>],
    query: &'a CatalogQuery,
    upper_ns: UnixNanos,
    heap: BinaryHeap<Reverse<HeapCursor>>,
}

impl<'a> Iterator for CatalogCausalIter<'a> {
    type Item = &'a CatalogEvent;

    fn next(&mut self) -> Option<Self::Item> {
        let Reverse(cur) = self.heap.pop()?;
        let part = &self.partitions[cur.part_id];
        let yielded = &part[cur.idx];

        if let Some(next_idx) = next_matching_cursor(part, cur.idx + 1, self.upper_ns, self.query) {
            let next_ev = &part[next_idx];
            self.heap.push(Reverse(HeapCursor {
                ts: next_ev.visible_at_ns(),
                priority: next_ev.causal_tie_priority(),
                part_id: cur.part_id,
                idx: next_idx,
            }));
        }

        Some(yielded)
    }
}

#[cfg(test)]
mod tests {
    use stratyx_book::BookEvent;
    use stratyx_core::{
        EventTimestamps, LotQty, PriceTicks, Result, Side, SymbolId, UnixNanos, VenueId,
        VenueOrderId,
    };

    use crate::{
        Bar, CatalogEvent, CatalogQuery, CorporateAction, DataCatalog, DbnAction, DbnBidAskPair,
        DbnDecodedPayload, DbnMbp1Record, DbnMbp10Record, DbnMetadataHeader, DbnOhlcvRecord,
        DbnSchema, DbnTradeRecord, FundamentalPoint, TradeTick, decode_framed_dbn,
    };

    #[test]
    fn k_way_data_catalog_enforces_strict_zero_lookahead_causal_ordering() -> Result<()> {
        let aapl = SymbolId::new("AAPL")?;
        let msft = SymbolId::new("MSFT")?;

        let mut catalog = DataCatalog::new();
        // Bar opens at t=100, seals at t=500 -> MUST stream at t=500, NEVER at t=100!
        catalog.register_bars(&[Bar {
            symbol: aapl,
            open_ns: UnixNanos(100),
            close_ns: UnixNanos(500),
            open: PriceTicks(18_500),
            high: PriceTicks(18_550),
            low: PriceTicks(18_490),
            close: PriceTicks(18_520),
            volume: LotQty(1_000),
            signed_volume: LotQty(200),
            tick_lot_notional: 18_520_000,
            trade_count: 12,
        }]);
        // Fundamental period_end = t=50, known_at = t=350 -> MUST stream at t=350, NEVER t=50!
        catalog.register_fundamentals(&[FundamentalPoint::new(
            aapl,
            UnixNanos(50),
            UnixNanos(350),
            "eps",
            1.64,
        )?]);
        // Trade at t=200
        catalog.register_trades(
            VenueId(1),
            aapl,
            &[TradeTick {
                timestamp_ns: UnixNanos(200),
                price: PriceTicks(18_510),
                qty: LotQty(50),
                aggressor_side: Side::Buy,
            }],
        );
        // Split at t=200 -> tie-breaks BEFORE the t=200 trade!
        catalog.register_corporate_actions(
            aapl,
            &[CorporateAction::Split {
                ex_date_ns: UnixNanos(200),
                numerator: 2,
                denominator: 1,
            }],
        );
        // MSFT trade at t=250 (filtered out when querying AAPL only)
        catalog.register_trades(
            VenueId(2),
            msft,
            &[TradeTick {
                timestamp_ns: UnixNanos(250),
                price: PriceTicks(42_000),
                qty: LotQty(10),
                aggressor_side: Side::Sell,
            }],
        );

        let q = CatalogQuery {
            symbols: Some(vec![aapl]),
            start_ns: Some(UnixNanos(100)),
            end_ns: Some(UnixNanos(600)),
        };
        let streamed: Vec<&CatalogEvent> = catalog.stream_causal(&q).collect();
        assert_eq!(streamed.len(), 4);
        assert!(matches!(streamed[0], CatalogEvent::CorporateAction { .. }));
        assert!(matches!(streamed[1], CatalogEvent::Trade { .. }));
        assert!(matches!(streamed[2], CatalogEvent::Fundamental(_)));
        assert!(matches!(streamed[3], CatalogEvent::Bar(_)));
        assert_eq!(streamed[2].visible_at_ns(), UnixNanos(350));
        assert_eq!(streamed[3].visible_at_ns(), UnixNanos(500));

        // Multi-schema DBN MBP-1, MBP-10, Trades, and OHLCV codecs
        let mut levels = [DbnBidAskPair::default(); 10];
        levels[0] = DbnBidAskPair {
            bid_px_1e9: 185_000_000_000,
            ask_px_1e9: 185_050_000_000,
            bid_sz: 200,
            ask_sz: 150,
            bid_ct: 4,
            ask_ct: 3,
        };
        let mbp10 = DbnMbp10Record {
            ts_event: UnixNanos(1_000),
            ts_recv: UnixNanos(1_010),
            price_1e9: 185_000_000_000,
            size: 200,
            instrument_id: 7,
            action: DbnAction::Add,
            side: Side::Buy,
            depth: 0,
            levels,
        };
        let hdr = DbnMetadataHeader {
            schema: DbnSchema::Mbp10,
            start_ns: UnixNanos(0),
            end_ns: UnixNanos(2_000),
            symbol_mappings: vec![(7, aapl)],
        };
        let mut framed = hdr.encode();
        framed.extend_from_slice(&mbp10.encode());
        let (dec_hdr, payload) = decode_framed_dbn(&framed, msft, 10_000_000)?;
        assert_eq!(dec_hdr.schema, DbnSchema::Mbp10);
        assert!(matches!(payload, DbnDecodedPayload::BookEvents(ref evs) if evs.len() == 2));

        let mbp1 = DbnMbp1Record {
            ts_event: UnixNanos(1_000),
            ts_recv: UnixNanos(1_005),
            price_1e9: 185_000_000_000,
            size: 100,
            instrument_id: 7,
            action: DbnAction::Add,
            side: Side::Buy,
            depth: 0,
            bbo: levels[0],
        };
        assert_eq!(DbnMbp1Record::decode(&mbp1.encode())?, mbp1);

        let tr = DbnTradeRecord {
            ts_event: UnixNanos(1_500),
            ts_recv: UnixNanos(1_505),
            price_1e9: 185_050_000_000,
            size: 25,
            instrument_id: 7,
            aggressor_side: Side::Buy,
        };
        assert_eq!(DbnTradeRecord::decode(&tr.encode())?, tr);

        let ohlcv = DbnOhlcvRecord {
            ts_event: UnixNanos(1_000_000_000),
            open_1e9: 185_000_000_000,
            high_1e9: 186_000_000_000,
            low_1e9: 184_500_000_000,
            close_1e9: 185_750_000_000,
            volume: 5_000,
            instrument_id: 7,
        };
        assert_eq!(DbnOhlcvRecord::decode(&ohlcv.encode())?, ohlcv);

        #[cfg(feature = "parquet")]
        {
            use crate::{
                FillRecordRow, compress_dbn_zst, read_bars_parquet_bytes,
                read_book_events_parquet_bytes, read_fills_parquet_bytes,
                read_trades_parquet_bytes, write_bars_parquet_bytes,
                write_book_events_parquet_bytes, write_fills_parquet_bytes,
                write_trades_parquet_bytes,
            };

            let zst = compress_dbn_zst(&framed, 3)?;
            let (z_hdr, z_payload) = decode_framed_dbn(&zst, msft, 10_000_000)?;
            assert_eq!(z_hdr, dec_hdr);
            assert_eq!(z_payload, payload);

            let sample_bars = [Bar {
                symbol: aapl,
                open_ns: UnixNanos(100),
                close_ns: UnixNanos(200),
                open: PriceTicks(18_500),
                high: PriceTicks(18_600),
                low: PriceTicks(18_450),
                close: PriceTicks(18_550),
                volume: LotQty(400),
                signed_volume: LotQty(100),
                tick_lot_notional: 18_550 * 400,
                trade_count: 8,
            }];
            let pq_bars = write_bars_parquet_bytes(&sample_bars)?;
            assert_eq!(read_bars_parquet_bytes(&pq_bars)?, sample_bars);

            let sample_trades = [tr.to_trade_tick(10_000_000)];
            let pq_trades = write_trades_parquet_bytes(&sample_trades)?;
            assert_eq!(read_trades_parquet_bytes(&pq_trades)?, sample_trades);

            let sample_evs = [BookEvent::AddOrder {
                symbol: aapl,
                order_id: VenueOrderId(42),
                side: Side::Buy,
                price: PriceTicks(18_500),
                qty: LotQty(100),
                timestamps: EventTimestamps {
                    ts_event: UnixNanos(500),
                    ts_wire: UnixNanos(510),
                    ts_local: UnixNanos(510),
                },
            }];
            let pq_evs = write_book_events_parquet_bytes(&sample_evs)?;
            assert_eq!(read_book_events_parquet_bytes(&pq_evs)?, sample_evs);

            let sample_fills = [FillRecordRow {
                fill_ns: UnixNanos(1_000),
                venue: String::from("NASDAQ"),
                symbol: aapl,
                side: Side::Buy,
                qty: 100.0,
                fill_price: 185.02,
                mid_at_fill: 185.00,
                mid_plus_1s: 185.05,
                fee_cash: 0.30,
            }];
            let pq_fills = write_fills_parquet_bytes(&sample_fills)?;
            assert_eq!(read_fills_parquet_bytes(&pq_fills)?, sample_fills);
        }
        Ok(())
    }
}
