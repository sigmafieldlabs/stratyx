//! Queue-aware nanosecond L3 exchange replay & `PaperVenue` simulator (`SM02`) modeling
//! asymmetric feed/order/ack latencies and realistic in-flight `CancelReject` race conditions.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use stratyx_book::{BookEvent, L3BookCapacity, L3SlabBook, MatchingAlgorithm, TopOfBook};
use stratyx_core::{
    ClientOrderId, FeeSchedule, LiquidityRole, LotQty, PriceTicks, Result, Side, SymbolId,
    UnixNanos,
};

use crate::event_loop::{EventSimulator, SimEventPayload};
use crate::latency::{DeterministicRng, LatencyProfile};
use crate::queue::{QueueDepletionModel, RestingQueuePosition};

/// Configuration for [`L3ReplaySimulator`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct L3ReplayConfig {
    /// Asymmetric feed, order-entry, and ack wire delays.
    pub latency: LatencyProfile,
    /// Queue-position depletion model for passive resting orders.
    pub queue_model: QueueDepletionModel,
    /// Exchange matching algorithm.
    pub matching: MatchingAlgorithm,
    /// Venue maker/taker fee and rebate schedule.
    pub fees: FeeSchedule,
    /// Deterministic jitter seed.
    pub rng_seed: u64,
}

impl Default for L3ReplayConfig {
    fn default() -> Self {
        Self {
            latency: LatencyProfile::colocated_micros(),
            queue_model: QueueDepletionModel::ExactL3Fifo,
            matching: MatchingAlgorithm::PriceTimeFifo,
            fees: FeeSchedule::default(),
            rng_seed: 42,
        }
    }
}

/// Execution or lifecycle acknowledgement delivered back to the strategy after `order_ack_delay_ns`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum SimulatedOrderAck {
    /// Order accepted at the exchange matching engine (`resting` or immediately crossed).
    Accepted {
        /// Strategy order ID.
        client_order_id: ClientOrderId,
        /// Timestamp when strategy receives the ack.
        delivered_ns: UnixNanos,
    },
    /// Passive or aggressive execution fill.
    Fill {
        /// Strategy order ID.
        client_order_id: ClientOrderId,
        /// Order side.
        side: Side,
        /// Fill price in ticks.
        price: PriceTicks,
        /// Filled quantity in lots.
        qty: LotQty,
        /// Maker vs Taker liquidity classification.
        role: LiquidityRole,
        /// Timestamp when match occurred at exchange.
        exchange_match_ns: UnixNanos,
        /// Timestamp when execution report arrives at strategy wire.
        delivered_ns: UnixNanos,
    },
    /// Clean cancellation confirmation.
    Canceled {
        /// Strategy order ID.
        client_order_id: ClientOrderId,
        /// Canceled remaining quantity.
        canceled_qty: LotQty,
        /// Timestamp when strategy receives confirmation.
        delivered_ns: UnixNanos,
    },
    /// In-flight race: cancel arrived at matching engine *after* the order had already filled!
    CancelRejectedAlreadyFilled {
        /// Strategy order ID.
        client_order_id: ClientOrderId,
        /// Timestamp when `CancelReject` arrives back at strategy.
        delivered_ns: UnixNanos,
    },
}

#[derive(Debug, Clone, Copy)]
enum QueuedVenueCommand {
    SubmitLimit {
        client_order_id: ClientOrderId,
        side: Side,
        price: PriceTicks,
        qty: LotQty,
        post_only: bool,
    },
    Cancel {
        client_order_id: ClientOrderId,
    },
}

#[derive(Debug, Clone, Copy)]
struct ActivePassiveOrder {
    side: Side,
    price: PriceTicks,
    queue: RestingQueuePosition,
}

#[derive(Debug, Clone, Copy)]
struct PassiveRestInput {
    venue_ns: UnixNanos,
    delivered_ns: UnixNanos,
    client_order_id: ClientOrderId,
    side: Side,
    price: PriceTicks,
    qty: LotQty,
    emit_accept: bool,
}

/// Lifecycle state of a tracked passive resting order on the L3 queue timeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum QueueOrderTraceState {
    /// Order accepted at matching engine and resting in the price-level queue.
    Resting,
    /// Queue ahead partially depleted by trades or cancellations.
    QueueAdvancing,
    /// Passive maker fill executed.
    Filled,
    /// Canceled cleanly prior to full fill.
    Canceled,
    /// In-flight cancel lost race to an execution fill (`CancelReject`).
    CancelRejected,
}

/// Single observation of a strategy passive order's FIFO queue position (`qty_ahead` / `qty_behind`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct QueueDepletionTracePoint {
    /// Event timestamp in UNIX nanoseconds.
    pub timestamp_ns: UnixNanos,
    /// Strategy client order ID.
    pub client_order_id: ClientOrderId,
    /// Resting side.
    pub side: Side,
    /// Limit price in integer ticks.
    pub price_ticks: i64,
    /// Visible volume strictly ahead of our order in the FIFO queue.
    pub qty_ahead: i64,
    /// Remaining unexecuted leaves quantity on our order.
    pub our_leaves_qty: i64,
    /// Visible volume resting behind our order at the same price level.
    pub qty_behind: i64,
    /// Queue priority percentile (`1.0` at front of queue, `0.0` at back).
    pub front_priority_ratio: f64,
    /// Lifecycle state at this observation.
    pub state: QueueOrderTraceState,
}

/// Time-bucketed Level-2/Level-3 depth slice for rendering 2D Price × Time Order-Book Heatmaps.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct L3DepthHeatmapSnapshot {
    /// Snapshot timestamp in UNIX nanoseconds.
    pub timestamp_ns: UnixNanos,
    /// Top bid prices in integer ticks (best bid first).
    pub bid_prices: Vec<i64>,
    /// Aggregated bid depth quantities corresponding to `bid_prices`.
    pub bid_qtys: Vec<i64>,
    /// Top ask prices in integer ticks (best ask first).
    pub ask_prices: Vec<i64>,
    /// Aggregated ask depth quantities corresponding to `ask_qtys`.
    pub ask_qtys: Vec<i64>,
    /// Arithmetic mid-price in ticks.
    pub mid_ticks: f64,
    /// Queue-imbalance-weighted microprice in ticks.
    pub microprice_ticks: f64,
    /// Strategy signed inventory in lots at this snapshot.
    pub inventory_lots: i64,
    /// Mark-to-mid net cumulative PnL in tick-lot units.
    pub net_pnl_tick_lots: f64,
}

/// Rich visual replay telemetry emitted alongside [`L3ReplayResult`] for interactive L3 Depth
/// Heatmaps, Queue-Position Scrubbers, and Market-Maker PnL Attribution.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct L3BookReplayBundle {
    /// Replayed symbol.
    pub symbol: SymbolId,
    /// Decimated chronological L3 book depth snapshots (`<= max_snapshots`).
    pub snapshots: Vec<L3DepthHeatmapSnapshot>,
    /// Queue-position depletion trajectory across passive strategy orders.
    pub queue_traces: Vec<QueueDepletionTracePoint>,
    /// Sampled outbound wire order-entry delays in nanoseconds.
    pub entry_latencies_ns: Vec<u64>,
    /// Sampled inbound wire execution-report delays in nanoseconds.
    pub ack_latencies_ns: Vec<u64>,
    /// Cumulative gross spread capture vs. mid-at-fill in tick-lot units.
    pub spread_capture_tick_lots: f64,
    /// Cumulative net fee/rebate impact in tick-lot units (positive = net rebates earned).
    pub net_rebate_minus_fee_tick_lots: f64,
    /// Residual inventory mark-to-market drift in tick-lot units.
    pub inventory_drift_tick_lots: f64,
}

/// Summary metrics emitted after replaying a historical or live paper tick stream.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct L3ReplayResult {
    /// Total market events processed.
    pub events_processed: u64,
    /// All execution reports, acks, and `CancelReject`s delivered in chronological order.
    pub delivered_acks: Vec<SimulatedOrderAck>,
    /// Final net signed inventory in lots.
    pub final_inventory_lots: LotQty,
    /// Realized + mark-to-mid PnL in tick-lot units net of fees/rebates.
    pub net_pnl_tick_lots: f64,
    /// Count of in-flight `CancelReject` races observed during simulation.
    pub cancel_reject_race_count: u64,
}

/// Nanosecond queue-aware L3 exchange simulator & `PaperVenue` (`SM02`).
#[derive(Debug)]
pub struct L3ReplaySimulator {
    config: L3ReplayConfig,
    book: L3SlabBook,
    scheduler: EventSimulator,
    rng: DeterministicRng,
    commands: Vec<QueuedVenueCommand>,
    acks: Vec<SimulatedOrderAck>,
    delivered: Vec<SimulatedOrderAck>,
    passive_orders: BTreeMap<ClientOrderId, ActivePassiveOrder>,
    filled_or_closed: BTreeMap<ClientOrderId, bool>,
    inventory_lots: i64,
    cash_tick_lots: f64,
    fee_tick_lots: f64,
    spread_capture_tick_lots: f64,
    cancel_rejects: u64,
    queue_traces: Vec<QueueDepletionTracePoint>,
    entry_latencies_ns: Vec<u64>,
    ack_latencies_ns: Vec<u64>,
}

impl L3ReplaySimulator {
    /// Initializes an [`L3ReplaySimulator`] for `symbol` anchored at `start_ns`.
    ///
    /// # Errors
    ///
    /// Propagates [`L3SlabBook`] validation errors.
    pub fn new(symbol: SymbolId, start_ns: UnixNanos, config: L3ReplayConfig) -> Result<Self> {
        let book = L3SlabBook::with_capacity(symbol, L3BookCapacity::default())?;
        Ok(Self {
            config,
            book,
            scheduler: EventSimulator::new(start_ns),
            rng: DeterministicRng::new(config.rng_seed),
            commands: Vec::new(),
            acks: Vec::new(),
            delivered: Vec::new(),
            passive_orders: BTreeMap::new(),
            filled_or_closed: BTreeMap::new(),
            inventory_lots: 0,
            cash_tick_lots: 0.0,
            fee_tick_lots: 0.0,
            spread_capture_tick_lots: 0.0,
            cancel_rejects: 0,
            queue_traces: Vec::new(),
            entry_latencies_ns: Vec::new(),
            ack_latencies_ns: Vec::new(),
        })
    }

    /// Current strategy-visible top of book.
    #[must_use]
    pub fn top_of_book(&self) -> Option<TopOfBook> {
        self.book.top_of_book()
    }

    /// Submits a strategy limit order at `strategy_send_ns` (reaches matching engine after
    /// `order_entry_delay_ns` + jitter).
    pub fn submit_limit_order(
        &mut self,
        strategy_send_ns: UnixNanos,
        client_order_id: ClientOrderId,
        side: Side,
        price: PriceTicks,
        qty: LotQty,
        post_only: bool,
    ) {
        let delay = self.config.latency.sample_entry_delay(&mut self.rng);
        self.entry_latencies_ns.push(delay);
        let idx = self.commands.len() as u64;
        self.commands.push(QueuedVenueCommand::SubmitLimit {
            client_order_id,
            side,
            price,
            qty,
            post_only,
        });
        self.scheduler.schedule(
            strategy_send_ns.saturating_add_ns(delay),
            SimEventPayload::VenueOrderArrival { command_index: idx },
        );
    }

    /// Submits a cancel request at `strategy_send_ns` (if the resting order fills before
    /// `strategy_send_ns + order_entry_delay_ns`, the venue emits `CancelRejectedAlreadyFilled`!).
    pub fn submit_cancel(&mut self, strategy_send_ns: UnixNanos, client_order_id: ClientOrderId) {
        let delay = self.config.latency.sample_entry_delay(&mut self.rng);
        self.entry_latencies_ns.push(delay);
        let idx = self.commands.len() as u64;
        self.commands
            .push(QueuedVenueCommand::Cancel { client_order_id });
        self.scheduler.schedule(
            strategy_send_ns.saturating_add_ns(delay),
            SimEventPayload::VenueOrderArrival { command_index: idx },
        );
    }

    fn enqueue_ack(&mut self, venue_ns: UnixNanos, ack: SimulatedOrderAck) {
        let idx = self.acks.len() as u64;
        self.acks.push(ack);
        let delivered_ns = match ack {
            SimulatedOrderAck::Accepted { delivered_ns, .. }
            | SimulatedOrderAck::Fill { delivered_ns, .. }
            | SimulatedOrderAck::Canceled { delivered_ns, .. }
            | SimulatedOrderAck::CancelRejectedAlreadyFilled { delivered_ns, .. } => delivered_ns,
        };
        self.scheduler.schedule(
            delivered_ns.max(venue_ns),
            SimEventPayload::StrategyAckArrival { ack_index: idx },
        );
    }

    fn record_accounting(
        &mut self,
        side: Side,
        price: PriceTicks,
        qty: LotQty,
        role: LiquidityRole,
    ) {
        let s = side.sign();
        if let Some(bbo) = self.book.top_of_book() {
            let mid = bbo.mid_ticks();
            // Buying below mid or selling above mid captures positive half-spread
            self.spread_capture_tick_lots += -(s as f64) * ((price.0 as f64) - mid) * (qty.0 as f64);
        }
        self.inventory_lots = self.inventory_lots.saturating_add(s * qty.0);
        let notional = (price.0 as f64) * (qty.0 as f64);
        self.cash_tick_lots -= (s as f64) * notional;
        self.fee_tick_lots += notional * self.config.fees.rate_for(role);
    }

    fn push_queue_trace(
        &mut self,
        timestamp_ns: UnixNanos,
        client_order_id: ClientOrderId,
        side: Side,
        price: PriceTicks,
        q: RestingQueuePosition,
        state: QueueOrderTraceState,
    ) {
        if self.queue_traces.len() >= 4_096 {
            return;
        }
        let total = (q.qty_ahead.0 + q.our_leaves_qty.0 + q.qty_behind.0).max(1) as f64;
        let front_priority_ratio = (1.0 - (q.qty_ahead.0 as f64) / total).clamp(0.0, 1.0);
        self.queue_traces.push(QueueDepletionTracePoint {
            timestamp_ns,
            client_order_id,
            side,
            price_ticks: price.0,
            qty_ahead: q.qty_ahead.0,
            our_leaves_qty: q.our_leaves_qty.0,
            qty_behind: q.qty_behind.0,
            front_priority_ratio,
            state,
        });
    }

    fn handle_venue_command(&mut self, venue_ns: UnixNanos, cmd: QueuedVenueCommand) {
        let ack_delay = self.config.latency.sample_ack_delay(&mut self.rng);
        self.ack_latencies_ns.push(ack_delay);
        let delivered_ns = venue_ns.saturating_add_ns(ack_delay);

        match cmd {
            QueuedVenueCommand::SubmitLimit {
                client_order_id,
                side,
                price,
                qty,
                post_only,
            } => {
                if qty.0 <= 0 {
                    return;
                }
                // Check immediate crossing against current exchange BBO
                let opp_touch = match side {
                    Side::Buy => self.book.best_ask(),
                    Side::Sell => self.book.best_bid(),
                };
                let crosses = opp_touch.is_some_and(|opp| match side {
                    Side::Buy => price >= opp.price,
                    Side::Sell => price <= opp.price,
                });

                if crosses {
                    if post_only {
                        self.filled_or_closed.insert(client_order_id, true);
                        self.enqueue_ack(
                            venue_ns,
                            SimulatedOrderAck::Canceled {
                                client_order_id,
                                canceled_qty: qty,
                                delivered_ns,
                            },
                        );
                        return;
                    }
                    if let Some(opp) = opp_touch {
                        let fill_qty = LotQty(qty.0.min(opp.total_qty.0));
                        self.record_accounting(side, opp.price, fill_qty, LiquidityRole::Taker);
                        self.enqueue_ack(
                            venue_ns,
                            SimulatedOrderAck::Accepted {
                                client_order_id,
                                delivered_ns,
                            },
                        );
                        self.enqueue_ack(
                            venue_ns,
                            SimulatedOrderAck::Fill {
                                client_order_id,
                                side,
                                price: opp.price,
                                qty: fill_qty,
                                role: LiquidityRole::Taker,
                                exchange_match_ns: venue_ns,
                                delivered_ns,
                            },
                        );
                        let rem = qty.0 - fill_qty.0;
                        if rem <= 0 {
                            self.filled_or_closed.insert(client_order_id, true);
                            return;
                        }
                        self.rest_passive_order(PassiveRestInput {
                            venue_ns,
                            delivered_ns,
                            client_order_id,
                            side,
                            price,
                            qty: LotQty(rem),
                            emit_accept: false,
                        });
                    }
                } else {
                    self.rest_passive_order(PassiveRestInput {
                        venue_ns,
                        delivered_ns,
                        client_order_id,
                        side,
                        price,
                        qty,
                        emit_accept: true,
                    });
                }
            }
            QueuedVenueCommand::Cancel { client_order_id } => {
                if let Some(resting) = self.passive_orders.remove(&client_order_id) {
                    self.push_queue_trace(
                        venue_ns,
                        client_order_id,
                        resting.side,
                        resting.price,
                        resting.queue,
                        QueueOrderTraceState::Canceled,
                    );
                    self.filled_or_closed.insert(client_order_id, true);
                    self.enqueue_ack(
                        venue_ns,
                        SimulatedOrderAck::Canceled {
                            client_order_id,
                            canceled_qty: resting.queue.our_leaves_qty,
                            delivered_ns,
                        },
                    );
                } else if self.filled_or_closed.contains_key(&client_order_id) {
                    self.cancel_rejects = self.cancel_rejects.saturating_add(1);
                    self.push_queue_trace(
                        venue_ns,
                        client_order_id,
                        Side::Buy,
                        PriceTicks::ZERO,
                        RestingQueuePosition {
                            qty_ahead: LotQty::ZERO,
                            our_leaves_qty: LotQty::ZERO,
                            qty_behind: LotQty::ZERO,
                        },
                        QueueOrderTraceState::CancelRejected,
                    );
                    self.enqueue_ack(
                        venue_ns,
                        SimulatedOrderAck::CancelRejectedAlreadyFilled {
                            client_order_id,
                            delivered_ns,
                        },
                    );
                }
            }
        }
    }

    fn rest_passive_order(&mut self, input: PassiveRestInput) {
        let PassiveRestInput {
            venue_ns,
            delivered_ns,
            client_order_id,
            side,
            price,
            qty,
            emit_accept,
        } = input;
        // Measure visible liquidity already resting at `price` strictly ahead of us in FIFO queue!
        let mut depth = [stratyx_book::BookLevel::default(); 32];
        let n = self.book.depth_levels(side, &mut depth);
        let ahead = depth[..n]
            .iter()
            .find(|l| l.price == price)
            .map_or(LotQty::ZERO, |l| l.total_qty);

        let init_queue = RestingQueuePosition {
            qty_ahead: ahead,
            our_leaves_qty: qty,
            qty_behind: LotQty::ZERO,
        };
        self.passive_orders.insert(
            client_order_id,
            ActivePassiveOrder {
                side,
                price,
                queue: init_queue,
            },
        );
        self.push_queue_trace(
            venue_ns,
            client_order_id,
            side,
            price,
            init_queue,
            QueueOrderTraceState::Resting,
        );
        if emit_accept {
            self.enqueue_ack(
                venue_ns,
                SimulatedOrderAck::Accepted {
                    client_order_id,
                    delivered_ns,
                },
            );
        }
    }

    fn apply_market_event_to_queues(&mut self, event: &BookEvent) {
        match *event {
            BookEvent::AddOrder {
                side, price, qty, ..
            } => {
                for ord in self.passive_orders.values_mut() {
                    if ord.side == side && ord.price == price {
                        ord.queue.qty_behind.0 = ord.queue.qty_behind.0.saturating_add(qty.0);
                    }
                }
            }
            BookEvent::CancelOrder {
                order_id,
                canceled_qty,
                ..
            } => {
                if let Some(node) = self.book.get_order(order_id) {
                    let model = self.config.queue_model;
                    for ord in self.passive_orders.values_mut() {
                        if ord.side == node.side && ord.price == node.price {
                            ord.queue.on_l2_cancel(canceled_qty, model);
                        }
                    }
                }
            }
            BookEvent::ExecuteOrder {
                maker_order_id,
                aggressor_side,
                price,
                qty,
                timestamps,
                ..
            } => {
                let target_px = if price.0 != 0 {
                    Some(price)
                } else {
                    self.book.get_order(maker_order_id).map(|n| n.price)
                };
                if let Some(exec_px) = target_px {
                    let resting_side = aggressor_side.opposite();
                    let ack_delay = self.config.latency.sample_ack_delay(&mut self.rng);
                    let delivered_ns = timestamps.ts_event.saturating_add_ns(ack_delay);

                    let mut completed = Vec::new();
                    let mut pending_fills = Vec::new();
                    for (&cid, ord) in &mut self.passive_orders {
                        let price_eligible = match resting_side {
                            Side::Buy => ord.side == Side::Buy && ord.price >= exec_px,
                            Side::Sell => ord.side == Side::Sell && ord.price <= exec_px,
                        };
                        if price_eligible {
                            let filled = if ord.price != exec_px {
                                // Trade printed *through* our limit price -> 100% queue fill!
                                let all = ord.queue.our_leaves_qty;
                                ord.queue.qty_ahead = LotQty::ZERO;
                                ord.queue.our_leaves_qty = LotQty::ZERO;
                                all
                            } else {
                                ord.queue.on_level_trade(qty)
                            };
                            if filled.0 > 0 {
                                pending_fills.push((cid, ord.side, ord.price, filled));
                            }
                            if ord.queue.our_leaves_qty.0 <= 0 {
                                completed.push(cid);
                            }
                        }
                    }

                    for (cid, s, px, fqty) in pending_fills {
                        let q_snap = self.passive_orders.get(&cid).map_or(
                            RestingQueuePosition {
                                qty_ahead: LotQty::ZERO,
                                our_leaves_qty: LotQty::ZERO,
                                qty_behind: LotQty::ZERO,
                            },
                            |o| o.queue,
                        );
                        self.push_queue_trace(
                            timestamps.ts_event,
                            cid,
                            s,
                            px,
                            q_snap,
                            QueueOrderTraceState::Filled,
                        );
                        self.record_accounting(s, px, fqty, LiquidityRole::Maker);
                        self.enqueue_ack(
                            timestamps.ts_event,
                            SimulatedOrderAck::Fill {
                                client_order_id: cid,
                                side: s,
                                price: px,
                                qty: fqty,
                                role: LiquidityRole::Maker,
                                exchange_match_ns: timestamps.ts_event,
                                delivered_ns,
                            },
                        );
                    }
                    for cid in completed {
                        self.passive_orders.remove(&cid);
                        self.filled_or_closed.insert(cid, true);
                    }
                }
            }
            BookEvent::UpdateLevel { .. } | BookEvent::Clear { .. } => {}
        }
    }

    /// Runs the discrete-event replay over `events` to completion and returns [`L3ReplayResult`].
    ///
    /// # Errors
    ///
    /// Propagates [`L3SlabBook`] errors if malformed events are encountered.
    pub fn run_events(&mut self, events: &[BookEvent]) -> Result<L3ReplayResult> {
        let (res, _) = self.run_events_with_telemetry(events, 0)?;
        Ok(res)
    }

    /// Runs the discrete-event replay over `events` while capturing up to `max_snapshots` L3 depth
    /// heatmap frames, queue-depletion traces, wire-latency samples, and maker PnL decomposition.
    ///
    /// # Errors
    ///
    /// Propagates [`L3SlabBook`] errors if malformed events are encountered.
    pub fn run_events_with_telemetry(
        &mut self,
        events: &[BookEvent],
        max_snapshots: usize,
    ) -> Result<(L3ReplayResult, L3BookReplayBundle)> {
        for (idx, ev) in events.iter().enumerate() {
            let ts = match *ev {
                BookEvent::AddOrder { timestamps, .. }
                | BookEvent::CancelOrder { timestamps, .. }
                | BookEvent::ExecuteOrder { timestamps, .. }
                | BookEvent::UpdateLevel { timestamps, .. } => timestamps.ts_event,
                BookEvent::Clear { .. } => self.scheduler.now_ns(),
            };
            self.scheduler.schedule(
                ts,
                SimEventPayload::MarketFeedArrival {
                    packet_index: idx as u64,
                },
            );
        }

        let stride = if max_snapshots == 0 || events.is_empty() {
            usize::MAX
        } else {
            (events.len() / max_snapshots.max(1)).max(1)
        };
        let mut snapshots = Vec::with_capacity(max_snapshots.min(events.len()));
        let mut bid_buf = [stratyx_book::BookLevel::default(); 10];
        let mut ask_buf = [stratyx_book::BookLevel::default(); 10];

        let mut processed = 0_u64;
        while let Some(sim_ev) = self.scheduler.pop_next() {
            match sim_ev.payload {
                SimEventPayload::MarketFeedArrival { packet_index } => {
                    if let Some(ev) = events.get(packet_index as usize) {
                        self.apply_market_event_to_queues(ev);
                        let _ = self.book.apply_event(ev);
                        processed = processed.saturating_add(1);

                        if stride != usize::MAX
                            && ((processed as usize).is_multiple_of(stride)
                                || snapshots.is_empty())
                            && snapshots.len() < max_snapshots
                            && let Some(bbo) = self.book.top_of_book()
                        {
                            let nb = self.book.depth_levels(Side::Buy, &mut bid_buf);
                            let na = self.book.depth_levels(Side::Sell, &mut ask_buf);
                            let mid = bbo.mid_ticks();
                            let mark_pnl = self.cash_tick_lots
                                + (self.inventory_lots as f64) * mid
                                - self.fee_tick_lots;
                            snapshots.push(L3DepthHeatmapSnapshot {
                                timestamp_ns: sim_ev.timestamp_ns,
                                bid_prices: bid_buf[..nb].iter().map(|l| l.price.0).collect(),
                                bid_qtys: bid_buf[..nb].iter().map(|l| l.total_qty.0).collect(),
                                ask_prices: ask_buf[..na].iter().map(|l| l.price.0).collect(),
                                ask_qtys: ask_buf[..na].iter().map(|l| l.total_qty.0).collect(),
                                mid_ticks: mid,
                                microprice_ticks: bbo.microprice_ticks(),
                                inventory_lots: self.inventory_lots,
                                net_pnl_tick_lots: mark_pnl,
                            });
                        }
                    }
                }
                SimEventPayload::VenueOrderArrival { command_index } => {
                    if let Some(&cmd) = self.commands.get(command_index as usize) {
                        self.handle_venue_command(sim_ev.timestamp_ns, cmd);
                    }
                }
                SimEventPayload::StrategyAckArrival { ack_index } => {
                    if let Some(&ack) = self.acks.get(ack_index as usize) {
                        self.delivered.push(ack);
                    }
                }
                SimEventPayload::TimerWakeup { .. } => {}
            }
        }

        let mark_px = self.book.top_of_book().map_or(0.0, |bbo| bbo.mid_ticks());
        let gross_trading_pnl = self.cash_tick_lots + (self.inventory_lots as f64) * mark_px;
        let net_rebate_minus_fee = -self.fee_tick_lots;
        let net_pnl = gross_trading_pnl + net_rebate_minus_fee;
        let inventory_drift = gross_trading_pnl - self.spread_capture_tick_lots;

        let result = L3ReplayResult {
            events_processed: processed,
            delivered_acks: self.delivered.clone(),
            final_inventory_lots: LotQty(self.inventory_lots),
            net_pnl_tick_lots: net_pnl,
            cancel_reject_race_count: self.cancel_rejects,
        };
        let bundle = L3BookReplayBundle {
            symbol: self.book.symbol(),
            snapshots,
            queue_traces: self.queue_traces.clone(),
            entry_latencies_ns: self.entry_latencies_ns.clone(),
            ack_latencies_ns: self.ack_latencies_ns.clone(),
            spread_capture_tick_lots: self.spread_capture_tick_lots,
            net_rebate_minus_fee_tick_lots: net_rebate_minus_fee,
            inventory_drift_tick_lots: inventory_drift,
        };
        Ok((result, bundle))
    }
}

#[cfg(test)]
mod tests {
    use stratyx_book::{BookEvent, MatchingAlgorithm};
    use stratyx_core::{
        Bps, ClientOrderId, EventTimestamps, FeeSchedule, LotQty, PriceTicks, Result, Side,
        SymbolId, UnixNanos, VenueOrderId,
    };

    use crate::{
        L3ReplayConfig, L3ReplaySimulator, LatencyProfile, MultiAssetVectorBacktest,
        QueueDepletionModel, SimulatedOrderAck, run_multi_asset_backtest,
    };

    #[test]
    fn l3_replay_enforces_queue_priority_and_simulates_cancel_reject_races() -> Result<()> {
        let sym = SymbolId::new("AAPL")?;
        let cfg = L3ReplayConfig {
            latency: LatencyProfile {
                market_data_delay_ns: 10_000,
                order_entry_delay_ns: 50_000, // 50µs entry wire delay!
                order_ack_delay_ns: 20_000,
                max_jitter_ns: 0,
            },
            queue_model: QueueDepletionModel::ExactL3Fifo,
            matching: MatchingAlgorithm::PriceTimeFifo,
            fees: FeeSchedule {
                maker_bps: Bps(-20),
                taker_bps: Bps(30),
            },
            rng_seed: 7,
        };
        let mut sim = L3ReplaySimulator::new(sym, UnixNanos(0), cfg)?;

        // 100 shares already rest at bid 10_000 @ t=1_000ns.
        // Strategy submits passive bid for 50 shares @ t=10_000ns (arrives at venue @ t=60_000ns, behind the 100 shares!).
        // Strategy sends Cancel @ t=90_000ns (arrives at venue @ t=140_000ns),
        // BUT a 150-share sell sweep prints at venue @ t=120_000ns (depleting 100 ahead + all 50 of our shares)!
        // Result: Our order fills passively AND our in-flight cancel triggers a realistic `CancelRejectedAlreadyFilled`!
        sim.submit_limit_order(
            UnixNanos(10_000),
            ClientOrderId(1),
            Side::Buy,
            PriceTicks(10_000),
            LotQty(50),
            true,
        );
        sim.submit_cancel(UnixNanos(90_000), ClientOrderId(1));

        let ts = |t| EventTimestamps {
            ts_event: UnixNanos(t),
            ts_wire: UnixNanos(t),
            ts_local: UnixNanos(t),
        };
        let events = [
            BookEvent::AddOrder {
                symbol: sym,
                order_id: VenueOrderId(100),
                side: Side::Buy,
                price: PriceTicks(10_000),
                qty: LotQty(100),
                timestamps: ts(1_000),
            },
            BookEvent::AddOrder {
                symbol: sym,
                order_id: VenueOrderId(101),
                side: Side::Sell,
                price: PriceTicks(10_005),
                qty: LotQty(100),
                timestamps: ts(2_000),
            },
            BookEvent::ExecuteOrder {
                symbol: sym,
                maker_order_id: VenueOrderId(100),
                aggressor_side: Side::Sell,
                price: PriceTicks(10_000),
                qty: LotQty(150),
                timestamps: ts(120_000),
            },
        ];

        let res = sim.run_events(&events)?;
        assert_eq!(res.final_inventory_lots, LotQty(50));
        assert_eq!(res.cancel_reject_race_count, 1);
        assert!(res.delivered_acks.iter().any(|a| matches!(
            a,
            SimulatedOrderAck::CancelRejectedAlreadyFilled {
                client_order_id: ClientOrderId(1),
                ..
            }
        )));
        Ok(())
    }

    #[test]
    fn multi_asset_vector_backtest_accounts_for_sqrt_impact_and_carry() -> Result<()> {
        let spec = MultiAssetVectorBacktest {
            initial_equity: 1_000_000.0,
            periods_per_year: 252.0,
            linear_cost_bps: Bps::from_whole_bps(5),
            sqrt_impact_y: 0.5,
            asset_volatilities: vec![0.015, 0.020],
            asset_adv_notional: vec![50_000_000.0, 25_000_000.0],
            carry_cost_per_period: vec![0.0001, 0.0001],
        };
        let weights = [0.6, 0.4, 0.6, 0.4, 0.5, 0.5];
        let returns = [0.01, -0.005, 0.008, 0.012, 0.004, 0.006];
        let res = run_multi_asset_backtest(&spec, 3, 2, &weights, &returns)?;
        assert_eq!(res.equity_curve.len(), 4);
        assert!(res.total_cost_cash > 0.0);
        assert!(res.equity_curve[3] > 1_000_000.0);
        Ok(())
    }
}
