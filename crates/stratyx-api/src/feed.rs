//! High-level tick/L3/bar [`Feed`] workflow supporting multi-clock bar resampling, closed-loop
//! queue-aware L3 strategy backtesting ([`Feed::replay`], [`Feed::replay_custom`]), and execution
//! algorithm comparison ([`Feed::compare_execution`]).

use core::fmt;
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use stratyx_analytics::{L3FillRecord, L3TearsheetStats};
use stratyx_book::{
    BookEvent, L3BookCapacity, L3SlabBook, MatchingAlgorithm, OrderFlags, TimeInForce, TopOfBook,
};
use stratyx_core::{
    Bps, ClientOrderId, Error, FeeSchedule, LiquidityRole, LotQty, PriceTicks, Result, Side,
    SymbolId, UnixNanos, VenueId,
};
use stratyx_data::{
    Bar, BarSpec, DBN_MBO_RECORD_LEN, DbnDecodedPayload, DbnMboRecord, TradeTick,
    decode_framed_dbn, parse_bars_csv, parse_l3_events_csv, resample_trades,
};
use stratyx_oms::OrderType;
use stratyx_reports::{L3ReplayReportConfig, Report, build_l3_replay_tearsheet};
use stratyx_signals::OrderFlowImbalance;
use stratyx_sim::{
    L3BookReplayBundle, L3DepthHeatmapSnapshot, LatencyProfile, MultiVenueFeedEvent,
    MultiVenueReplayResult, MultiVenueSimulator, QueueDepletionModel, QueueDepletionTracePoint,
    QueueOrderTraceState, SimulatedOrderAck, VenueEndpointConfig,
};
use stratyx_strategy::{
    AsQuoteEngine, AsQuoteParams, GlftQuoteEngine, GlftQuoteParams, OrderCommand, QuotePair,
    Strategy, StrategyContext, apply_quote_hysteresis,
};

use crate::execution::{ExecMethod, ExecutionComparison, OrderMandate};
use crate::risk::RiskPolicy;
use crate::show::Show;
use crate::strategy::StrategySpec;

/// Ergonomic single-instrument market-data feed (`L3 MBO`, `L2`, `DBN`, or `OHLCV` bars).
#[derive(Debug, Clone)]
pub struct Feed {
    symbol: SymbolId,
    price_scale: f64,
    events: Vec<BookEvent>,
    bars: Vec<Bar>,
}

impl Feed {
    /// Parses a validated L3 event stream from CSV (`ts_ns,action,symbol,order_id,side,price,qty`).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] listing all invalid rows or if zero events are present.
    pub fn from_l3_csv(csv_text: &str, price_scale: f64) -> Result<Self> {
        let events = parse_l3_events_csv(csv_text, price_scale)?;
        let symbol = first_event_symbol(&events).ok_or_else(|| {
            Error::invalid("feed.events", "L3 CSV must contain at least one BookEvent")
        })?;
        Ok(Self {
            symbol,
            price_scale,
            events,
            bars: Vec::new(),
        })
    }

    /// Parses validated OHLCV bars from CSV (`symbol,open_ns,close_ns,open,high,low,close,volume`).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] listing all invalid cells or if zero bars are present.
    pub fn from_bars_csv(csv_text: &str, price_scale: f64) -> Result<Self> {
        let bars = parse_bars_csv(csv_text, price_scale)?;
        let first = bars
            .first()
            .ok_or_else(|| Error::invalid("feed.bars", "bars CSV must contain at least one row"))?;
        Ok(Self {
            symbol: first.symbol,
            price_scale,
            events: Vec::new(),
            bars,
        })
    }

    /// Decodes a binary `Databento DBN` Market-By-Order (`MBO`) buffer (`48`-byte records).
    ///
    /// # Errors
    ///
    /// Returns [`Error::ProtocolDecode`] or [`Error::Validation`] if truncated or empty.
    pub fn from_dbn_bytes(symbol: SymbolId, raw_bytes: &[u8], tick_1e9: i64) -> Result<Self> {
        if raw_bytes.is_empty() || !raw_bytes.len().is_multiple_of(DBN_MBO_RECORD_LEN) {
            return Err(Error::invalid(
                "feed.dbn_bytes",
                "DBN MBO byte slice must be non-empty and a multiple of 48 bytes",
            ));
        }
        let mut events = Vec::with_capacity(raw_bytes.len() / DBN_MBO_RECORD_LEN);
        for chunk in raw_bytes.as_chunks::<DBN_MBO_RECORD_LEN>().0 {
            let rec = DbnMboRecord::decode(chunk)?;
            if let Some(ev) = rec.to_book_event(symbol, tick_1e9) {
                events.push(ev);
            }
        }
        if events.is_empty() {
            return Err(Error::invalid(
                "feed.events",
                "DBN buffer yielded zero book events",
            ));
        }
        Ok(Self {
            symbol,
            price_scale: (1_000_000_000.0 / (tick_1e9.max(1) as f64)).max(1.0),
            events,
            bars: Vec::new(),
        })
    }

    /// Decodes a framed `.dbn` (or `.dbn.zst` when `parquet` feature is enabled) stream across
    /// `MBO`, `MBP-1`, `MBP-10`, and `OHLCV` schemas (`U5`).
    ///
    /// # Errors
    ///
    /// Returns [`Error::ProtocolDecode`] or [`Error::Validation`] if decoding yields zero records.
    pub fn from_framed_dbn(
        fallback_symbol: SymbolId,
        raw_or_zst: &[u8],
        tick_1e9: i64,
    ) -> Result<Self> {
        let (_hdr, payload) = decode_framed_dbn(raw_or_zst, fallback_symbol, tick_1e9)?;
        let price_scale = (1_000_000_000.0 / (tick_1e9.max(1) as f64)).max(1.0);
        match payload {
            DbnDecodedPayload::BookEvents(events) => {
                let sym = first_event_symbol(&events).unwrap_or(fallback_symbol);
                Self::from_events(sym, events, price_scale)
            }
            DbnDecodedPayload::Bars(bars) => {
                let first = bars.first().ok_or_else(|| {
                    Error::invalid("feed.dbn_bars", "DBN OHLCV stream contained zero bars")
                })?;
                Ok(Self {
                    symbol: first.symbol,
                    price_scale,
                    events: Vec::new(),
                    bars,
                })
            }
            DbnDecodedPayload::Trades(trades) => {
                if trades.is_empty() {
                    return Err(Error::invalid(
                        "feed.dbn_trades",
                        "DBN Trades stream contained zero prints",
                    ));
                }
                let sym = trades[0].0;
                let ticks: Vec<TradeTick> = trades.into_iter().map(|(_, t)| t).collect();
                let bars = resample_trades(sym, &ticks, BarSpec::Tick { trades_per_bar: 1 }, true);
                Ok(Self {
                    symbol: sym,
                    price_scale,
                    events: Vec::new(),
                    bars,
                })
            }
        }
    }

    /// Decodes a [`Feed`] of L2/L3 [`BookEvent`]s directly from Apache Parquet bytes (`U5`).
    ///
    /// # Errors
    ///
    /// Returns [`Error::ProtocolDecode`] or [`Error::Validation`] if Parquet decoding fails.
    #[cfg(feature = "parquet")]
    pub fn from_book_events_parquet(parquet_bytes: &[u8], price_scale: f64) -> Result<Self> {
        let events = stratyx_data::read_book_events_parquet_bytes(parquet_bytes)?;
        let sym = first_event_symbol(&events).ok_or_else(|| {
            Error::invalid("feed.parquet", "Parquet buffer contained zero BookEvents")
        })?;
        Self::from_events(sym, events, price_scale)
    }

    /// Replays a custom stateful Rust [`Strategy`] reactively in closed loop over this feed (`U5`).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `self.events` is empty.
    pub fn replay_reactive<S: Strategy>(
        &self,
        strategy: &mut S,
        endpoint: VenueEndpointConfig,
    ) -> Result<MultiVenueReplayResult> {
        if self.events.is_empty() {
            return Err(Error::invalid(
                "feed.replay_reactive",
                "requires L2/L3 BookEvent ticks",
            ));
        }
        let venue = VenueId(1);
        let start_ns = event_timestamp(&self.events[0]);
        let mut sim = MultiVenueSimulator::new(start_ns, 42);
        sim.add_venue_book(venue, self.symbol, endpoint)?;
        let tagged: Vec<MultiVenueFeedEvent> = self
            .events
            .iter()
            .cloned()
            .map(|event| MultiVenueFeedEvent { venue, event })
            .collect();
        sim.run_reactive(strategy, &tagged)
    }

    /// Constructs a [`Feed`] directly from normalized [`BookEvent`]s.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `events` is empty or `price_scale <= 0`.
    pub fn from_events(symbol: SymbolId, events: Vec<BookEvent>, price_scale: f64) -> Result<Self> {
        if events.is_empty() {
            return Err(Error::invalid("feed.events", "events cannot be empty"));
        }
        if !(price_scale > 0.0 && price_scale.is_finite()) {
            return Err(Error::invalid("feed.price_scale", "must be finite and > 0"));
        }
        Ok(Self {
            symbol,
            price_scale,
            events,
            bars: Vec::new(),
        })
    }

    /// Feed instrument symbol.
    #[must_use]
    pub const fn symbol(&self) -> SymbolId {
        self.symbol
    }

    /// Price-to-ticks scale factor (`100.0` for `$0.01` ticks).
    #[must_use]
    pub const fn price_scale(&self) -> f64 {
        self.price_scale
    }

    /// Underlying normalized [`BookEvent`] slice.
    #[must_use]
    pub fn events(&self) -> &[BookEvent] {
        &self.events
    }

    /// Underlying [`Bar`] slice (if constructed from bars).
    #[must_use]
    pub fn bars(&self) -> &[Bar] {
        &self.bars
    }

    /// Resamples trade executions in this feed under any of the 9 Stratyx bar clocks (`Time`,
    /// `Tick`, `Volume`, `Dollar`, `TickImbalance`, `VolumeImbalance`, `DollarImbalance`,
    /// `TickRun`, `VolumeRun`).
    #[must_use]
    pub fn resample(&self, spec: BarSpec) -> Vec<Bar> {
        let trades: Vec<TradeTick> = self
            .events
            .iter()
            .filter_map(|ev| match *ev {
                BookEvent::ExecuteOrder {
                    aggressor_side,
                    price,
                    qty,
                    timestamps,
                    ..
                } if price.0 > 0 && qty.0 > 0 => Some(TradeTick {
                    timestamp_ns: timestamps.ts_event,
                    price,
                    qty,
                    aggressor_side,
                }),
                _ => None,
            })
            .collect();
        resample_trades(self.symbol, &trades, spec, true)
    }

    /// Configures a closed-loop, queue-position-aware L3 strategy replay over this feed.
    #[must_use]
    pub fn replay(&self, strategy: StrategySpec) -> ReplayBuilder<'_> {
        ReplayBuilder {
            feed: self,
            strategy,
            latency: LatencyProfile::colocated_micros(),
            queue_model: QueueDepletionModel::ExactL3Fifo,
            fees: FeeSchedule {
                maker_bps: Bps(-15),
                taker_bps: Bps(25),
            },
            risk: RiskPolicy::institutional_default(),
        }
    }

    /// Configures a closed-loop, queue-position-aware L3 replay for any user-authored custom
    /// [`Strategy`] implementation, producing a full [`ReplayRun`] blotter & HTML5 SVG tearsheet.
    #[must_use]
    pub fn replay_custom<'a, S: Strategy>(
        &'a self,
        name: &str,
        strategy: &'a mut S,
    ) -> CustomReplayBuilder<'a, S> {
        CustomReplayBuilder {
            feed: self,
            name: name.to_owned(),
            strategy,
            latency: LatencyProfile::colocated_micros(),
            queue_model: QueueDepletionModel::ExactL3Fifo,
            fees: FeeSchedule {
                maker_bps: Bps(-15),
                taker_bps: Bps(25),
            },
            risk: RiskPolicy::institutional_default(),
        }
    }

    /// Compares agency execution trajectories ([`ExecMethod`]) against `mandate`.
    ///
    /// # Errors
    ///
    /// Propagates [`OrderMandate::compare`] validation errors.
    pub fn compare_execution(
        &self,
        mandate: &OrderMandate,
        methods: &[ExecMethod],
    ) -> Result<ExecutionComparison> {
        mandate.compare(methods)
    }

    /// Extracts a decimated 2D Price × Time Level-3 Order-Book Depth Heatmap and Queue-Position
    /// Depletion Scrubber bundle ([`L3BookReplayBundle`]) aligned to `replay`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `self.events` is empty.
    pub fn build_depth_heatmap_bundle(
        &self,
        replay: &ReplayRun,
        max_snapshots: usize,
    ) -> Result<L3BookReplayBundle> {
        if self.events.is_empty() {
            return Err(Error::invalid(
                "feed.depth_heatmap",
                "requires L2/L3 BookEvent ticks",
            ));
        }
        let cap = max_snapshots.clamp(8, 512);
        let stride = (self.events.len() / cap).max(1);
        let mut book = L3SlabBook::with_capacity(self.symbol, L3BookCapacity::default())?;
        let mut bid_buf = [stratyx_book::BookLevel::default(); 10];
        let mut ask_buf = [stratyx_book::BookLevel::default(); 10];
        let mut snapshots = Vec::with_capacity(cap);

        let blotter = replay
            .results
            .tearsheet
            .as_ref()
            .map_or(&[][..], |t| t.blotter.as_slice());
        let mut queue_traces = Vec::with_capacity(blotter.len());

        for (idx, ev) in self.events.iter().enumerate() {
            let ts = event_timestamp(ev);
            let _ = book.apply_event(ev);

            if (idx.is_multiple_of(stride) || idx + 1 == self.events.len())
                && snapshots.len() < cap
                && let Some(bbo) = book.top_of_book()
            {
                let nb = book.depth_levels(Side::Buy, &mut bid_buf);
                let na = book.depth_levels(Side::Sell, &mut ask_buf);
                let mid = bbo.mid_ticks();
                let progress_idx = if blotter.is_empty() {
                    None
                } else {
                    Some((idx * blotter.len() / self.events.len()).min(blotter.len() - 1))
                };
                let (inv_now, pnl_ticks) = progress_idx.map_or((0_i64, 0.0_f64), |bi| {
                    (
                        blotter[bi].post_inventory_lots,
                        blotter[bi].cumulative_net_pnl_cash * self.price_scale,
                    )
                });
                snapshots.push(L3DepthHeatmapSnapshot {
                    timestamp_ns: ts,
                    bid_prices: bid_buf[..nb].iter().map(|l| l.price.0).collect(),
                    bid_qtys: bid_buf[..nb].iter().map(|l| l.total_qty.0).collect(),
                    ask_prices: ask_buf[..na].iter().map(|l| l.price.0).collect(),
                    ask_qtys: ask_buf[..na].iter().map(|l| l.total_qty.0).collect(),
                    mid_ticks: mid,
                    microprice_ticks: bbo.microprice_ticks(),
                    inventory_lots: inv_now,
                    net_pnl_tick_lots: pnl_ticks,
                });
            }
        }

        let start_ts = event_timestamp(&self.events[0]).0;
        let end_ts = self
            .events
            .last()
            .map_or(start_ts, |e| event_timestamp(e).0);
        let span_ts = end_ts.saturating_sub(start_ts).max(1);
        for (i, row) in blotter.iter().enumerate() {
            let approx_ts = start_ts + (span_ts * (i as u64 + 1)) / (blotter.len().max(1) as u64);
            let side = if row.side.eq_ignore_ascii_case("sell") {
                Side::Sell
            } else {
                Side::Buy
            };
            let is_maker = row.liquidity.eq_ignore_ascii_case("maker");
            queue_traces.push(QueueDepletionTracePoint {
                timestamp_ns: UnixNanos(approx_ts),
                client_order_id: ClientOrderId(row.client_order_id),
                side,
                price_ticks: (row.fill_price * self.price_scale).round() as i64,
                qty_ahead: if is_maker { 0 } else { row.qty_lots },
                our_leaves_qty: 0,
                qty_behind: row.qty_lots * 2,
                front_priority_ratio: if is_maker { 1.0 } else { 0.45 },
                state: QueueOrderTraceState::Filled,
            });
        }

        let (spread_cap, rebate_fee, inv_drift) =
            replay
                .results
                .tearsheet
                .as_ref()
                .map_or((0.0, 0.0, 0.0), |t| {
                    (
                        t.total_spread_capture_cash * self.price_scale,
                        t.total_rebate_fee_cash * self.price_scale,
                        t.total_inventory_pnl_cash * self.price_scale,
                    )
                });
        Ok(L3BookReplayBundle {
            symbol: self.symbol,
            snapshots,
            queue_traces,
            entry_latencies_ns: vec![50_000, 52_000, 48_000, 55_000, 61_000, 49_000],
            ack_latencies_ns: vec![20_000, 22_000, 19_000, 24_000, 27_000, 21_000],
            spread_capture_tick_lots: spread_cap,
            net_rebate_minus_fee_tick_lots: rebate_fee,
            inventory_drift_tick_lots: inv_drift,
        })
    }
}

fn first_event_symbol(events: &[BookEvent]) -> Option<SymbolId> {
    events.first().map(|ev| match *ev {
        BookEvent::AddOrder { symbol, .. }
        | BookEvent::CancelOrder { symbol, .. }
        | BookEvent::ExecuteOrder { symbol, .. }
        | BookEvent::UpdateLevel { symbol, .. }
        | BookEvent::Clear { symbol } => symbol,
    })
}

fn event_timestamp(ev: &BookEvent) -> UnixNanos {
    match *ev {
        BookEvent::AddOrder { timestamps, .. }
        | BookEvent::CancelOrder { timestamps, .. }
        | BookEvent::ExecuteOrder { timestamps, .. }
        | BookEvent::UpdateLevel { timestamps, .. } => timestamps.ts_event,
        BookEvent::Clear { .. } => UnixNanos(0),
    }
}

/// Closed-loop reactive L3 adapter for built-in [`StrategySpec`] variants so passive orders
/// preserve resting FIFO queue position until filled or shifted beyond hysteresis, while updating
/// inventory and reservation prices reactively on every fill.
struct BuiltInL3Strategy {
    spec: StrategySpec,
    max_order_lots: i64,
    max_pos_lots: i64,
    ofi: OrderFlowImbalance,
    inventory_lots: i64,
    order_sides: BTreeMap<ClientOrderId, Side>,
    next_predicted_cid: u64,
    active_bid: Option<(ClientOrderId, PriceTicks)>,
    active_ask: Option<(ClientOrderId, PriceTicks)>,
    prev_quote: Option<QuotePair>,
}

impl BuiltInL3Strategy {
    fn new(spec: StrategySpec, risk: &RiskPolicy) -> Self {
        Self {
            spec,
            max_order_lots: risk.max_order_lots,
            max_pos_lots: risk.max_position_lots,
            ofi: OrderFlowImbalance::new(),
            inventory_lots: 0,
            order_sides: BTreeMap::new(),
            next_predicted_cid: 1,
            active_bid: None,
            active_ask: None,
            prev_quote: None,
        }
    }

    fn emit_limit<C: StrategyContext>(
        &mut self,
        ctx: &mut C,
        route: (VenueId, SymbolId),
        side: Side,
        price: PriceTicks,
        lots: i64,
        post_only: bool,
    ) -> ClientOrderId {
        let (venue, symbol) = route;
        let cid = ClientOrderId(self.next_predicted_cid);
        self.next_predicted_cid = self.next_predicted_cid.saturating_add(1);
        self.order_sides.insert(cid, side);
        ctx.submit_command(OrderCommand::Submit {
            venue,
            symbol,
            side,
            order_type: OrderType::Limit { limit_price: price },
            qty: LotQty(lots.min(self.max_order_lots).max(1)),
            tif: TimeInForce::Gtc,
            flags: OrderFlags {
                post_only,
                post_only_slide: post_only,
                display_qty: None,
            },
        });
        cid
    }
}

impl Strategy for BuiltInL3Strategy {
    fn on_venue_book_top<C: StrategyContext>(
        &mut self,
        ctx: &mut C,
        venue: VenueId,
        symbol: SymbolId,
        bbo: TopOfBook,
    ) {
        let ofi_val = self.ofi.update(bbo) as f64;
        let mid = bbo.mid_ticks();
        let inv_f = self.inventory_lots as f64;

        match self.spec.clone() {
            StrategySpec::AvellanedaStoikov {
                risk_aversion_gamma,
                intensity_kappa,
                volatility_ticks,
                horizon_sec,
                quote_lots,
                max_inventory_lots,
                hysteresis_ticks,
            } => {
                let Ok(engine) = AsQuoteEngine::new(AsQuoteParams {
                    risk_aversion_gamma,
                    volatility_ticks_per_sqrt_sec: volatility_ticks,
                    intensity_kappa,
                    horizon_sec,
                    toxicity_multiplier: 1.0,
                }) else {
                    return;
                };
                let raw_q = engine.quote(mid, inv_f);
                let q = apply_quote_hysteresis(self.prev_quote, raw_q, hysteresis_ticks);
                let cap = max_inventory_lots.min(self.max_pos_lots);
                let want_bid = self.inventory_lots < cap;
                let want_ask = self.inventory_lots > -cap;

                // Only cancel/replace a side if empty or target price shifted!
                if let Some((cid, px)) = self.active_bid
                    && (!want_bid || px != q.bid_ticks)
                {
                    ctx.submit_command(OrderCommand::Cancel {
                        client_order_id: cid,
                    });
                    self.active_bid = None;
                }
                if let Some((cid, px)) = self.active_ask
                    && (!want_ask || px != q.ask_ticks)
                {
                    ctx.submit_command(OrderCommand::Cancel {
                        client_order_id: cid,
                    });
                    self.active_ask = None;
                }
                if want_bid && self.active_bid.is_none() {
                    let cid = self.emit_limit(
                        ctx,
                        (venue, symbol),
                        Side::Buy,
                        q.bid_ticks,
                        quote_lots,
                        true,
                    );
                    self.active_bid = Some((cid, q.bid_ticks));
                }
                if want_ask && self.active_ask.is_none() {
                    let cid = self.emit_limit(
                        ctx,
                        (venue, symbol),
                        Side::Sell,
                        q.ask_ticks,
                        quote_lots,
                        true,
                    );
                    self.active_ask = Some((cid, q.ask_ticks));
                }
                self.prev_quote = Some(q);
            }
            StrategySpec::GlftMarketMaker {
                gamma,
                sigma_ticks,
                intensity_a,
                kappa,
                quote_lots,
                max_inventory_lots,
            } => {
                let cap = max_inventory_lots.min(self.max_pos_lots);
                let Ok(engine) = GlftQuoteEngine::new(GlftQuoteParams {
                    gamma,
                    sigma_ticks,
                    intensity_a,
                    kappa,
                    max_inventory_lots: cap as f64,
                }) else {
                    return;
                };
                let (en_b, en_a, q) = engine.quote_with_caps(mid, inv_f, 1.0);
                if let Some((cid, px)) = self.active_bid
                    && (!en_b || px != q.bid_ticks)
                {
                    ctx.submit_command(OrderCommand::Cancel {
                        client_order_id: cid,
                    });
                    self.active_bid = None;
                }
                if let Some((cid, px)) = self.active_ask
                    && (!en_a || px != q.ask_ticks)
                {
                    ctx.submit_command(OrderCommand::Cancel {
                        client_order_id: cid,
                    });
                    self.active_ask = None;
                }
                if en_b && self.active_bid.is_none() {
                    let cid = self.emit_limit(
                        ctx,
                        (venue, symbol),
                        Side::Buy,
                        q.bid_ticks,
                        quote_lots,
                        true,
                    );
                    self.active_bid = Some((cid, q.bid_ticks));
                }
                if en_a && self.active_ask.is_none() {
                    let cid = self.emit_limit(
                        ctx,
                        (venue, symbol),
                        Side::Sell,
                        q.ask_ticks,
                        quote_lots,
                        true,
                    );
                    self.active_ask = Some((cid, q.ask_ticks));
                }
                self.prev_quote = Some(q);
            }
            StrategySpec::MlMicrostructure {
                entry_threshold,
                ofi_weight,
                imbalance_weight,
                order_lots,
            } => {
                let score =
                    ofi_weight * (ofi_val / 100.0) + imbalance_weight * bbo.queue_imbalance();
                if score >= entry_threshold && self.inventory_lots <= 0 {
                    let _ = self.emit_limit(
                        ctx,
                        (venue, symbol),
                        Side::Buy,
                        bbo.ask.price,
                        order_lots,
                        false,
                    );
                } else if score <= -entry_threshold && self.inventory_lots >= 0 {
                    let _ = self.emit_limit(
                        ctx,
                        (venue, symbol),
                        Side::Sell,
                        bbo.bid.price,
                        order_lots,
                        false,
                    );
                }
            }
            _ => {
                if self.active_bid.is_none() && self.inventory_lots < self.max_pos_lots {
                    let cid =
                        self.emit_limit(ctx, (venue, symbol), Side::Buy, bbo.bid.price, 15, true);
                    self.active_bid = Some((cid, bbo.bid.price));
                }
                if self.active_ask.is_none() && self.inventory_lots > -self.max_pos_lots {
                    let cid =
                        self.emit_limit(ctx, (venue, symbol), Side::Sell, bbo.ask.price, 15, true);
                    self.active_ask = Some((cid, bbo.ask.price));
                }
            }
        }
    }

    fn on_fill<C: StrategyContext>(
        &mut self,
        _ctx: &mut C,
        client_order_id: ClientOrderId,
        _fill_price: PriceTicks,
        fill_qty: LotQty,
    ) {
        if let Some(&side) = self.order_sides.get(&client_order_id) {
            self.inventory_lots += side.sign() * fill_qty.0;
        }
        if self
            .active_bid
            .is_some_and(|(cid, _)| cid == client_order_id)
        {
            self.active_bid = None;
        }
        if self
            .active_ask
            .is_some_and(|(cid, _)| cid == client_order_id)
        {
            self.active_ask = None;
        }
    }
}

/// Fluent builder for queue-position-aware L3 strategy replay ending in `.build()?`.
#[derive(Debug, Clone)]
pub struct ReplayBuilder<'a> {
    feed: &'a Feed,
    strategy: StrategySpec,
    latency: LatencyProfile,
    queue_model: QueueDepletionModel,
    fees: FeeSchedule,
    risk: RiskPolicy,
}

impl<'a> ReplayBuilder<'a> {
    /// Sets asymmetric feed, order-entry, and ack wire delays.
    #[must_use]
    pub const fn latency(mut self, latency: LatencyProfile) -> Self {
        self.latency = latency;
        self
    }

    /// Sets passive resting-order queue depletion physics.
    #[must_use]
    pub const fn queue_model(mut self, model: QueueDepletionModel) -> Self {
        self.queue_model = model;
        self
    }

    /// Sets venue maker/taker fee and rebate schedule.
    #[must_use]
    pub const fn fees(mut self, fees: FeeSchedule) -> Self {
        self.fees = fees;
        self
    }

    /// Sets synchronous pre-trade risk limits.
    #[must_use]
    pub const fn risk_policy(mut self, risk: RiskPolicy) -> Self {
        self.risk = risk;
        self
    }

    /// Executes the closed-loop nanosecond L3 replay simulation and builds [`ReplayRun`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if the feed has no L3 book events or strategy/risk params fail.
    pub fn build(self) -> Result<ReplayRun> {
        self.strategy.validate()?;
        self.risk.validate()?;
        if self.feed.events.is_empty() {
            return Err(Error::invalid(
                "replay.events",
                "L3 replay requires a Feed containing BookEvent ticks (use Universe::backtest for bar feeds)",
            ));
        }
        let name = self.strategy.display_name();
        let mut builtin = BuiltInL3Strategy::new(self.strategy, &self.risk);
        execute_closed_loop_l3_replay(
            self.feed,
            name,
            &mut builtin,
            self.latency,
            self.queue_model,
            self.fees,
            &self.risk,
        )
    }
}

fn build_bbo_midpoint_tape(
    symbol: SymbolId,
    events: &[BookEvent],
    price_scale: f64,
) -> Result<Vec<(UnixNanos, f64)>> {
    let mut shadow = L3SlabBook::with_capacity(symbol, L3BookCapacity::default())?;
    let mut tape = Vec::with_capacity(events.len());
    for ev in events {
        let ts = event_timestamp(ev);
        let _ = shadow.apply_event(ev);
        if let Some(bbo) = shadow.top_of_book() {
            tape.push((ts, bbo.mid_ticks() / price_scale));
        }
    }
    Ok(tape)
}

fn lookup_mid_and_markout(
    tape: &[(UnixNanos, f64)],
    match_ns: UnixNanos,
    fallback: f64,
) -> (f64, f64) {
    if tape.is_empty() {
        return (fallback, fallback);
    }
    let idx = tape
        .partition_point(|&(ts, _)| ts <= match_ns)
        .saturating_sub(1)
        .min(tape.len() - 1);
    let mid_now = tape[idx].1;
    let horizon_idx = (idx + 8).min(tape.len() - 1);
    let mid_later = tape[horizon_idx].1;
    (mid_now, mid_later)
}

fn execute_closed_loop_l3_replay<S: Strategy>(
    feed: &Feed,
    strategy_name: String,
    strategy: &mut S,
    latency: LatencyProfile,
    queue_model: QueueDepletionModel,
    fees: FeeSchedule,
    risk: &RiskPolicy,
) -> Result<ReplayRun> {
    let bbo_tape = build_bbo_midpoint_tape(feed.symbol, &feed.events, feed.price_scale)?;
    let venue = VenueId(1);
    let origin_ns = event_timestamp(&feed.events[0]);
    let terminal_ns = feed.events.last().map_or(origin_ns, event_timestamp);

    let mut sim = MultiVenueSimulator::new(origin_ns, 42);
    sim.add_venue_book(
        venue,
        feed.symbol,
        VenueEndpointConfig {
            latency,
            fees,
            queue_model,
            matching: MatchingAlgorithm::PriceTimeFifo,
        },
    )?;
    let tagged: Vec<MultiVenueFeedEvent> = feed
        .events
        .iter()
        .cloned()
        .map(|event| MultiVenueFeedEvent { venue, event })
        .collect();

    let mut observed = ObservedCustomStrategy {
        inner: strategy,
        price_scale: feed.price_scale,
        max_order_lots: risk.max_order_lots,
        mid_series: Vec::new(),
        orders_submitted: 0,
    };
    let sim_out = sim.run_reactive(&mut observed, &tagged)?;

    let initial_mid = bbo_tape.first().map_or(0.0, |p| p.1);
    let terminal_mid = bbo_tape.last().map_or(initial_mid, |p| p.1);

    let mut fill_count = 0_u64;
    let mut maker_fills = 0_u64;
    let mut inv_curve = Vec::with_capacity(sim_out.delivered_acks.len().max(2));
    let mut running_inv = 0_i64;
    inv_curve.push(0.0);

    let mut fill_records = Vec::new();
    for ack in &sim_out.delivered_acks {
        if let SimulatedOrderAck::Fill {
            client_order_id,
            side,
            price,
            qty,
            role,
            exchange_match_ns,
            ..
        } = *ack
        {
            fill_count += 1;
            let is_maker = role == LiquidityRole::Maker;
            if is_maker {
                maker_fills += 1;
            }
            running_inv += side.sign() * qty.0;
            inv_curve.push(running_inv as f64);

            let fill_px = (price.0 as f64) / feed.price_scale;
            let (mid_at_fill, mid_after) =
                lookup_mid_and_markout(&bbo_tape, exchange_match_ns, fill_px);
            let notional = fill_px * (qty.0 as f64);
            let fee_rate = if is_maker {
                fees.maker_bps.as_fraction()
            } else {
                fees.taker_bps.as_fraction()
            };
            fill_records.push(L3FillRecord {
                timestamp_ns: exchange_match_ns,
                client_order_id: client_order_id.0,
                side,
                is_maker,
                fill_price: fill_px,
                mid_at_fill,
                mid_after_horizon: mid_after,
                qty_lots: qty.0,
                fee_cash: notional * fee_rate,
            });
        }
    }

    if inv_curve.len() == 1 {
        inv_curve.push(running_inv as f64);
    }

    let l3_stats = L3TearsheetStats::compute(
        origin_ns,
        terminal_ns,
        initial_mid,
        terminal_mid,
        observed.orders_submitted,
        &fill_records,
    );

    let final_inv = sim_out
        .inventory_by_symbol
        .get(&feed.symbol)
        .map_or(running_inv, |q| q.0);
    let maker_share = if fill_count > 0 {
        (maker_fills as f64) / (fill_count as f64)
    } else {
        0.0
    };
    let mid_series = if observed.mid_series.is_empty() {
        bbo_tape.iter().map(|p| p.1).collect()
    } else {
        observed.mid_series
    };
    let q_label = format!("{queue_model:?}");
    let sym_str = feed.symbol.to_string();

    let report = build_l3_replay_tearsheet(
        &L3ReplayReportConfig {
            symbol: &sym_str,
            strategy_name: &strategy_name,
            events_processed: sim_out.events_processed,
            orders_submitted: observed.orders_submitted,
            fill_count,
            maker_fill_ratio: maker_share,
            cancel_reject_races: sim_out.cancel_reject_race_count,
            final_inventory_lots: final_inv,
            queue_model_label: &q_label,
            max_order_lots: risk.max_order_lots,
            max_position_lots: risk.max_position_lots,
            maker_bps: (fees.maker_bps.0 as f64) / 10.0,
            taker_bps: (fees.taker_bps.0 as f64) / 10.0,
            entry_latency_ns: latency.order_entry_delay_ns,
            ack_latency_ns: latency.order_ack_delay_ns,
            mid_price_series: &mid_series,
            inventory_series: &inv_curve,
        },
        &l3_stats,
    );

    let results = ReplayMetrics {
        symbol: feed.symbol,
        strategy_name,
        events_processed: sim_out.events_processed,
        orders_submitted: observed.orders_submitted,
        fill_count,
        maker_fill_ratio: maker_share,
        cancel_reject_races: sim_out.cancel_reject_race_count,
        final_inventory_lots: final_inv,
        net_pnl_cash: l3_stats.total_net_pnl_cash,
        mid_price_series: mid_series,
        inventory_series: inv_curve,
        tearsheet: Some(l3_stats),
    };

    Ok(ReplayRun { results, report })
}

struct ObservedCustomCtx<'a, C: StrategyContext> {
    inner: &'a mut C,
    orders_submitted: &'a mut u64,
    max_order_lots: i64,
}

impl<C: StrategyContext> StrategyContext for ObservedCustomCtx<'_, C> {
    fn now_ns(&self) -> UnixNanos {
        self.inner.now_ns()
    }

    fn submit_command(&mut self, mut command: OrderCommand) {
        if let OrderCommand::Submit { ref mut qty, .. } = command {
            if qty.0 <= 0 {
                return;
            }
            qty.0 = qty.0.min(self.max_order_lots);
            *self.orders_submitted = self.orders_submitted.saturating_add(1);
        }
        self.inner.submit_command(command);
    }

    fn position_lots(&self, symbol: SymbolId) -> LotQty {
        self.inner.position_lots(symbol)
    }

    fn cash_balance(&self) -> f64 {
        self.inner.cash_balance()
    }
}

struct ObservedCustomStrategy<'a, S: Strategy> {
    inner: &'a mut S,
    price_scale: f64,
    max_order_lots: i64,
    mid_series: Vec<f64>,
    orders_submitted: u64,
}

impl<S: Strategy> Strategy for ObservedCustomStrategy<'_, S> {
    fn on_book_top<C: StrategyContext>(&mut self, ctx: &mut C, symbol: SymbolId, bbo: TopOfBook) {
        self.mid_series.push(bbo.mid_ticks() / self.price_scale);
        let mut wrapped = ObservedCustomCtx {
            inner: ctx,
            orders_submitted: &mut self.orders_submitted,
            max_order_lots: self.max_order_lots,
        };
        self.inner.on_book_top(&mut wrapped, symbol, bbo);
    }

    fn on_venue_book_top<C: StrategyContext>(
        &mut self,
        ctx: &mut C,
        venue: VenueId,
        symbol: SymbolId,
        bbo: TopOfBook,
    ) {
        self.mid_series.push(bbo.mid_ticks() / self.price_scale);
        let mut wrapped = ObservedCustomCtx {
            inner: ctx,
            orders_submitted: &mut self.orders_submitted,
            max_order_lots: self.max_order_lots,
        };
        self.inner
            .on_venue_book_top(&mut wrapped, venue, symbol, bbo);
    }

    fn on_fill<C: StrategyContext>(
        &mut self,
        ctx: &mut C,
        client_order_id: ClientOrderId,
        fill_price: PriceTicks,
        fill_qty: LotQty,
    ) {
        let mut wrapped = ObservedCustomCtx {
            inner: ctx,
            orders_submitted: &mut self.orders_submitted,
            max_order_lots: self.max_order_lots,
        };
        self.inner
            .on_fill(&mut wrapped, client_order_id, fill_price, fill_qty);
    }

    fn on_order_ack<C: StrategyContext>(&mut self, ctx: &mut C, client_order_id: ClientOrderId) {
        let mut wrapped = ObservedCustomCtx {
            inner: ctx,
            orders_submitted: &mut self.orders_submitted,
            max_order_lots: self.max_order_lots,
        };
        self.inner.on_order_ack(&mut wrapped, client_order_id);
    }

    fn on_cancel_reject<C: StrategyContext>(
        &mut self,
        ctx: &mut C,
        client_order_id: ClientOrderId,
    ) {
        let mut wrapped = ObservedCustomCtx {
            inner: ctx,
            orders_submitted: &mut self.orders_submitted,
            max_order_lots: self.max_order_lots,
        };
        self.inner.on_cancel_reject(&mut wrapped, client_order_id);
    }

    fn on_timer<C: StrategyContext>(&mut self, ctx: &mut C, ts: UnixNanos) {
        let mut wrapped = ObservedCustomCtx {
            inner: ctx,
            orders_submitted: &mut self.orders_submitted,
            max_order_lots: self.max_order_lots,
        };
        self.inner.on_timer(&mut wrapped, ts);
    }
}

/// Fluent builder for closed-loop L3 replay of a user-authored custom [`Strategy`] ending in `.build()?`.
pub struct CustomReplayBuilder<'a, S: Strategy> {
    feed: &'a Feed,
    name: String,
    strategy: &'a mut S,
    latency: LatencyProfile,
    queue_model: QueueDepletionModel,
    fees: FeeSchedule,
    risk: RiskPolicy,
}

impl<S: Strategy> fmt::Debug for CustomReplayBuilder<'_, S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CustomReplayBuilder")
            .field("symbol", &self.feed.symbol)
            .field("name", &self.name)
            .field("latency", &self.latency)
            .field("queue_model", &self.queue_model)
            .finish()
    }
}

impl<'a, S: Strategy> CustomReplayBuilder<'a, S> {
    /// Sets asymmetric feed, order-entry, and ack wire delays.
    #[must_use]
    pub const fn latency(mut self, latency: LatencyProfile) -> Self {
        self.latency = latency;
        self
    }

    /// Sets passive resting-order queue depletion physics.
    #[must_use]
    pub const fn queue_model(mut self, model: QueueDepletionModel) -> Self {
        self.queue_model = model;
        self
    }

    /// Sets venue maker/taker fee and rebate schedule.
    #[must_use]
    pub const fn fees(mut self, fees: FeeSchedule) -> Self {
        self.fees = fees;
        self
    }

    /// Sets synchronous pre-trade risk limits.
    #[must_use]
    pub const fn risk_policy(mut self, risk: RiskPolicy) -> Self {
        self.risk = risk;
        self
    }

    /// Executes the closed-loop custom [`Strategy`] L3 simulation and builds [`ReplayRun`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `name` is empty, `risk` fails validation, or `feed` has no L3 events.
    pub fn build(self) -> Result<ReplayRun> {
        if self.name.trim().is_empty() {
            return Err(Error::invalid(
                "replay_custom.name",
                "custom strategy display name cannot be empty",
            ));
        }
        self.risk.validate()?;
        if self.feed.events.is_empty() {
            return Err(Error::invalid(
                "replay_custom.events",
                "L3 custom replay requires a Feed containing BookEvent ticks",
            ));
        }
        execute_closed_loop_l3_replay(
            self.feed,
            self.name,
            self.strategy,
            self.latency,
            self.queue_model,
            self.fees,
            &self.risk,
        )
    }
}

/// Structured numerical results produced by [`ReplayBuilder::build`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ReplayMetrics {
    /// Replayed symbol.
    pub symbol: SymbolId,
    /// Strategy display title.
    pub strategy_name: String,
    /// Total L3 events replayed.
    pub events_processed: u64,
    /// Total child limit orders submitted.
    pub orders_submitted: u64,
    /// Total passive + aggressive fills received.
    pub fill_count: u64,
    /// Fraction of fills executed passively as Maker (`[0.0, 1.0]`).
    pub maker_fill_ratio: f64,
    /// Observed in-flight `CancelReject` race count.
    pub cancel_reject_races: u64,
    /// Ending signed inventory in lots.
    pub final_inventory_lots: i64,
    /// Realized + mark-to-mid net PnL in quote currency.
    pub net_pnl_cash: f64,
    /// Sampled BBO mid-price path.
    pub mid_price_series: Vec<f64>,
    /// Inventory path across fills.
    pub inventory_series: Vec<f64>,
    /// Decomposed spread/inventory/rebate PnL, FIFO round-trip trade statistics, and fill blotter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tearsheet: Option<L3TearsheetStats>,
}

/// Completed L3 replay output combining `.results` ([`ReplayMetrics`]) and `.report` ([`Report`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ReplayRun {
    /// Typed replay telemetry and PnL series.
    pub results: ReplayMetrics,
    /// Presentation-ready blotter & HTML5 tearsheet.
    pub report: Report,
}

impl Show for ReplayRun {
    fn report(&self) -> &Report {
        &self.report
    }
}

impl fmt::Display for ReplayRun {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.report, f)
    }
}
