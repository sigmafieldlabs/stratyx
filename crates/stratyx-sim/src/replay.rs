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
    cancel_rejects: u64,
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
            cancel_rejects: 0,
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
        self.inventory_lots = self.inventory_lots.saturating_add(s * qty.0);
        let notional = (price.0 as f64) * (qty.0 as f64);
        self.cash_tick_lots -= (s as f64) * notional;
        self.fee_tick_lots += notional * self.config.fees.rate_for(role);
    }

    fn handle_venue_command(&mut self, venue_ns: UnixNanos, cmd: QueuedVenueCommand) {
        let ack_delay = self.config.latency.sample_ack_delay(&mut self.rng);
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

        self.passive_orders.insert(
            client_order_id,
            ActivePassiveOrder {
                side,
                price,
                queue: RestingQueuePosition {
                    qty_ahead: ahead,
                    our_leaves_qty: qty,
                    qty_behind: LotQty::ZERO,
                },
            },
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

        let mut processed = 0_u64;
        while let Some(sim_ev) = self.scheduler.pop_next() {
            match sim_ev.payload {
                SimEventPayload::MarketFeedArrival { packet_index } => {
                    if let Some(ev) = events.get(packet_index as usize) {
                        self.apply_market_event_to_queues(ev);
                        let _ = self.book.apply_event(ev);
                        processed = processed.saturating_add(1);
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
        let net_pnl =
            self.cash_tick_lots + (self.inventory_lots as f64) * mark_px - self.fee_tick_lots;

        Ok(L3ReplayResult {
            events_processed: processed,
            delivered_acks: self.delivered.clone(),
            final_inventory_lots: LotQty(self.inventory_lots),
            net_pnl_tick_lots: net_pnl,
            cancel_reject_race_count: self.cancel_rejects,
        })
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
