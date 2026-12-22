//! Reactive multi-venue, multi-symbol nanosecond discrete-event simulator (`U2`) running $M$
//! venues $\times$ $K$ instruments on a single causal clock with per-venue geographic latency
//! profiles, queue-position depletion, contingent stop triggers, and closed-loop [`Strategy`]
//! execution.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use stratyx_book::{
    BookEvent, BookLevel, ContingentOrder, ContingentOrderBook, L3BookCapacity, L3SlabBook,
    MatchingAlgorithm, MatchingEngine, OrderFlags, SelfTradePrevention, TimeInForce, TopOfBook,
    TriggerCondition,
};
use stratyx_core::{
    AccountId, ClientOrderId, Error, FeeSchedule, LiquidityRole, LotQty, PriceTicks, Result, Side,
    SymbolId, UnixNanos, VenueId, VenueOrderId,
};
use stratyx_oms::OrderType;
use stratyx_strategy::{OrderCommand, Strategy, StrategyContext};

use crate::event_loop::{EventSimulator, SimEventPayload};
use crate::latency::{DeterministicRng, LatencyProfile};
use crate::queue::{QueueDepletionModel, RestingQueuePosition};
use crate::replay::SimulatedOrderAck;

/// Composite `(VenueId, SymbolId)` routing key inside [`MultiVenueSimulator`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct VenueSymbolKey {
    /// Exchange venue identifier.
    pub venue: VenueId,
    /// Instrument symbol identifier.
    pub symbol: SymbolId,
}

/// Per-venue microstructure, fee, and geographic wire-latency configuration.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct VenueEndpointConfig {
    /// Wire delays between the strategy host and this venue.
    pub latency: LatencyProfile,
    /// Maker/taker fee and rebate schedule on this venue.
    pub fees: FeeSchedule,
    /// Queue-depletion rule for resting passive orders.
    pub queue_model: QueueDepletionModel,
    /// Exchange matching algorithm.
    pub matching: MatchingAlgorithm,
}

impl Default for VenueEndpointConfig {
    fn default() -> Self {
        Self {
            latency: LatencyProfile::colocated_micros(),
            fees: FeeSchedule::default(),
            queue_model: QueueDepletionModel::ExactL3Fifo,
            matching: MatchingAlgorithm::PriceTimeFifo,
        }
    }
}

/// Timestamped market-data event tagged with its originating [`VenueId`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct MultiVenueFeedEvent {
    /// Originating venue.
    pub venue: VenueId,
    /// Order-book event at exchange matching-engine time.
    pub event: BookEvent,
}

/// Summary telemetry produced by [`MultiVenueSimulator::run_reactive`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct MultiVenueReplayResult {
    /// Total exchange market-data events processed across all venues.
    pub events_processed: u64,
    /// Chronological sequence of all order acks, fills, and `CancelReject`s delivered to strategy.
    pub delivered_acks: Vec<SimulatedOrderAck>,
    /// Final net signed inventory in lots aggregated per [`SymbolId`].
    pub inventory_by_symbol: BTreeMap<SymbolId, LotQty>,
    /// Final net signed inventory broken down by `(VenueId, SymbolId)`.
    pub inventory_by_venue: BTreeMap<VenueSymbolKey, LotQty>,
    /// Realized + mark-to-mid PnL in tick-lot units net of per-venue maker/taker fees.
    pub net_pnl_tick_lots: f64,
    /// Total in-flight `CancelReject` races encountered across all venues.
    pub cancel_reject_race_count: u64,
}

#[derive(Debug)]
struct VenueBookInstance {
    config: VenueEndpointConfig,
    book: L3SlabBook,
    matcher: MatchingEngine,
    triggers: ContingentOrderBook,
    passive_orders: BTreeMap<ClientOrderId, RestingVenueOrder>,
}

#[derive(Debug, Clone, Copy)]
struct RestingVenueOrder {
    side: Side,
    price: PriceTicks,
    flags: OrderFlags,
    tif: TimeInForce,
    queue: RestingQueuePosition,
}

#[derive(Debug, Clone, Copy)]
enum InternalSimPacket {
    ExchangeMarketEvent {
        feed_index: usize,
    },
    StrategyFeedView {
        venue: VenueId,
        symbol: SymbolId,
        bbo: TopOfBook,
    },
}

#[derive(Debug, Clone, Copy)]
enum MultiVenueCommand {
    Submit {
        client_order_id: ClientOrderId,
        key: VenueSymbolKey,
        side: Side,
        order_type: OrderType,
        qty: LotQty,
        tif: TimeInForce,
        flags: OrderFlags,
    },
    SubmitTrigger {
        client_order_id: ClientOrderId,
        key: VenueSymbolKey,
        side: Side,
        qty: LotQty,
        condition: TriggerCondition,
        tif: TimeInForce,
    },
    Cancel {
        client_order_id: ClientOrderId,
        key: VenueSymbolKey,
    },
}

#[derive(Debug, Clone, Copy)]
struct RestOrderParams {
    venue_ns: UnixNanos,
    delivered_ns: UnixNanos,
    key: VenueSymbolKey,
    client_order_id: ClientOrderId,
    side: Side,
    price: PriceTicks,
    qty: LotQty,
    tif: TimeInForce,
    flags: OrderFlags,
    emit_accept: bool,
}

struct ReactiveStrategyCtx<'a> {
    now_ns: UnixNanos,
    inventory_by_venue: &'a BTreeMap<VenueSymbolKey, i64>,
    emitted: Vec<OrderCommand>,
}

impl StrategyContext for ReactiveStrategyCtx<'_> {
    fn now_ns(&self) -> UnixNanos {
        self.now_ns
    }

    fn submit_command(&mut self, command: OrderCommand) {
        self.emitted.push(command);
    }

    fn position_lots(&self, symbol: SymbolId) -> LotQty {
        let net: i64 = self
            .inventory_by_venue
            .iter()
            .filter(|&(k, _)| k.symbol == symbol)
            .map(|(_, &q)| q)
            .sum();
        LotQty(net)
    }
}

/// Reactive multi-venue, multi-symbol discrete-event exchange simulator (`U2`).
#[derive(Debug)]
pub struct MultiVenueSimulator {
    books: BTreeMap<VenueSymbolKey, VenueBookInstance>,
    scheduler: EventSimulator,
    rng: DeterministicRng,
    packets: Vec<InternalSimPacket>,
    commands: Vec<MultiVenueCommand>,
    acks: Vec<SimulatedOrderAck>,
    delivered: Vec<SimulatedOrderAck>,
    order_routes: BTreeMap<ClientOrderId, VenueSymbolKey>,
    closed_orders: BTreeMap<ClientOrderId, bool>,
    trigger_id_map: BTreeMap<VenueOrderId, (ClientOrderId, VenueSymbolKey, Side)>,
    inventory_by_venue: BTreeMap<VenueSymbolKey, i64>,
    last_fill_price_by_symbol: BTreeMap<SymbolId, f64>,
    cash_tick_lots: f64,
    fee_tick_lots: f64,
    cancel_rejects: u64,
    next_client_oid: u64,
    next_venue_oid: u64,
}

impl MultiVenueSimulator {
    /// Creates an empty [`MultiVenueSimulator`] anchored at `start_ns` with deterministic `rng_seed`.
    #[must_use]
    pub fn new(start_ns: UnixNanos, rng_seed: u64) -> Self {
        Self {
            books: BTreeMap::new(),
            scheduler: EventSimulator::new(start_ns),
            rng: DeterministicRng::new(rng_seed),
            packets: Vec::new(),
            commands: Vec::new(),
            acks: Vec::new(),
            delivered: Vec::new(),
            order_routes: BTreeMap::new(),
            closed_orders: BTreeMap::new(),
            trigger_id_map: BTreeMap::new(),
            inventory_by_venue: BTreeMap::new(),
            last_fill_price_by_symbol: BTreeMap::new(),
            cash_tick_lots: 0.0,
            fee_tick_lots: 0.0,
            cancel_rejects: 0,
            next_client_oid: 1,
            next_venue_oid: 1_000_000,
        }
    }

    /// Registers a simulated `(venue, symbol)` order book with its [`VenueEndpointConfig`].
    ///
    /// # Errors
    ///
    /// Propagates [`L3SlabBook`] initialization errors.
    pub fn add_venue_book(
        &mut self,
        venue: VenueId,
        symbol: SymbolId,
        config: VenueEndpointConfig,
    ) -> Result<()> {
        let book = L3SlabBook::with_capacity(symbol, L3BookCapacity::default())?;
        let matcher = MatchingEngine::with_capacity(config.matching, 64);
        self.books.insert(
            VenueSymbolKey { venue, symbol },
            VenueBookInstance {
                config,
                book,
                matcher,
                triggers: ContingentOrderBook::new(),
                passive_orders: BTreeMap::new(),
            },
        );
        Ok(())
    }

    /// Schedules a deterministic strategy timer callback (`Strategy::on_timer`) at `timestamp_ns`.
    pub fn schedule_timer(&mut self, timestamp_ns: UnixNanos, timer_id: u32) {
        self.scheduler
            .schedule(timestamp_ns, SimEventPayload::TimerWakeup { timer_id });
    }

    /// Parks a contingent stop/trailing/touch order sent by the strategy at `strategy_send_ns`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `(venue, symbol)` has not been registered.
    pub fn submit_contingent_order(
        &mut self,
        strategy_send_ns: UnixNanos,
        venue: VenueId,
        symbol: SymbolId,
        side: Side,
        qty: LotQty,
        condition: TriggerCondition,
    ) -> Result<ClientOrderId> {
        let key = VenueSymbolKey { venue, symbol };
        let Some(latency) = self.books.get(&key).map(|inst| inst.config.latency) else {
            return Err(Error::invalid(
                "multi_venue.route",
                "unregistered (venue, symbol) book",
            ));
        };
        let cid = self.alloc_client_oid();
        let delay = latency.sample_entry_delay(&mut self.rng);
        self.order_routes.insert(cid, key);
        let cmd_idx = self.commands.len() as u64;
        self.commands.push(MultiVenueCommand::SubmitTrigger {
            client_order_id: cid,
            key,
            side,
            qty,
            condition,
            tif: TimeInForce::Ioc,
        });
        self.scheduler.schedule(
            strategy_send_ns.saturating_add_ns(delay),
            SimEventPayload::VenueOrderArrival {
                command_index: cmd_idx,
            },
        );
        Ok(cid)
    }

    /// Current top-of-book on `(venue, symbol)`.
    #[must_use]
    pub fn venue_top_of_book(&self, venue: VenueId, symbol: SymbolId) -> Option<TopOfBook> {
        self.books
            .get(&VenueSymbolKey { venue, symbol })
            .and_then(|inst| inst.book.top_of_book())
    }

    fn alloc_client_oid(&mut self) -> ClientOrderId {
        let id = ClientOrderId(self.next_client_oid);
        self.next_client_oid = self.next_client_oid.saturating_add(1);
        id
    }

    fn alloc_venue_oid(&mut self) -> VenueOrderId {
        let id = VenueOrderId(self.next_venue_oid);
        self.next_venue_oid = self.next_venue_oid.saturating_add(1);
        id
    }

    fn record_fill(
        &mut self,
        key: VenueSymbolKey,
        side: Side,
        price: PriceTicks,
        qty: LotQty,
        role: LiquidityRole,
    ) {
        let fee_rate = self
            .books
            .get(&key)
            .map_or(0.0, |b| b.config.fees.rate_for(role));
        let s = side.sign();
        let inv = self.inventory_by_venue.entry(key).or_insert(0);
        *inv = inv.saturating_add(s * qty.0);
        self.last_fill_price_by_symbol
            .insert(key.symbol, price.0 as f64);
        let notional = (price.0 as f64) * (qty.0 as f64);
        self.cash_tick_lots -= (s as f64) * notional;
        self.fee_tick_lots += notional * fee_rate;
    }

    fn enqueue_ack(&mut self, venue_ns: UnixNanos, _key: VenueSymbolKey, ack: SimulatedOrderAck) {
        let idx = self.acks.len() as u64;
        let delivered_ns = match ack {
            SimulatedOrderAck::Accepted { delivered_ns, .. }
            | SimulatedOrderAck::Fill { delivered_ns, .. }
            | SimulatedOrderAck::Canceled { delivered_ns, .. }
            | SimulatedOrderAck::CancelRejectedAlreadyFilled { delivered_ns, .. } => delivered_ns,
        };
        self.acks.push(ack);
        self.scheduler.schedule(
            delivered_ns.max(venue_ns),
            SimEventPayload::StrategyAckArrival { ack_index: idx },
        );
    }

    fn dispatch_strategy_commands(&mut self, send_ns: UnixNanos, commands: Vec<OrderCommand>) {
        for cmd in commands {
            match cmd {
                OrderCommand::Submit {
                    venue,
                    symbol,
                    side,
                    order_type,
                    qty,
                    tif,
                    flags,
                } => {
                    let key = VenueSymbolKey { venue, symbol };
                    let Some(latency) = self.books.get(&key).map(|inst| inst.config.latency) else {
                        continue;
                    };
                    let cid = self.alloc_client_oid();
                    let delay = latency.sample_entry_delay(&mut self.rng);
                    self.order_routes.insert(cid, key);
                    let idx = self.commands.len() as u64;
                    self.commands.push(MultiVenueCommand::Submit {
                        client_order_id: cid,
                        key,
                        side,
                        order_type,
                        qty,
                        tif,
                        flags,
                    });
                    self.scheduler.schedule(
                        send_ns.saturating_add_ns(delay),
                        SimEventPayload::VenueOrderArrival { command_index: idx },
                    );
                }
                OrderCommand::Cancel { client_order_id } => {
                    let Some(&key) = self.order_routes.get(&client_order_id) else {
                        continue;
                    };
                    let Some(inst) = self.books.get(&key) else {
                        continue;
                    };
                    let delay = inst.config.latency.sample_entry_delay(&mut self.rng);
                    let idx = self.commands.len() as u64;
                    self.commands.push(MultiVenueCommand::Cancel {
                        client_order_id,
                        key,
                    });
                    self.scheduler.schedule(
                        send_ns.saturating_add_ns(delay),
                        SimEventPayload::VenueOrderArrival { command_index: idx },
                    );
                }
                OrderCommand::CancelAll { symbol } => {
                    let targets: Vec<(ClientOrderId, VenueSymbolKey)> = self
                        .order_routes
                        .iter()
                        .filter(|&(cid, k)| {
                            !self.closed_orders.contains_key(cid)
                                && symbol.is_none_or(|s| k.symbol == s)
                        })
                        .map(|(&cid, &k)| (cid, k))
                        .collect();
                    for (cid, key) in targets {
                        if let Some(inst) = self.books.get(&key) {
                            let delay = inst.config.latency.sample_entry_delay(&mut self.rng);
                            let idx = self.commands.len() as u64;
                            self.commands.push(MultiVenueCommand::Cancel {
                                client_order_id: cid,
                                key,
                            });
                            self.scheduler.schedule(
                                send_ns.saturating_add_ns(delay),
                                SimEventPayload::VenueOrderArrival { command_index: idx },
                            );
                        }
                    }
                }
                OrderCommand::Amend {
                    client_order_id,
                    new_limit_price,
                    new_qty,
                } => {
                    let Some(&key) = self.order_routes.get(&client_order_id) else {
                        continue;
                    };
                    let Some(inst) = self.books.get(&key) else {
                        continue;
                    };
                    let Some(existing) = inst.passive_orders.get(&client_order_id).copied() else {
                        continue;
                    };
                    let delay = inst.config.latency.sample_entry_delay(&mut self.rng);
                    let cancel_idx = self.commands.len() as u64;
                    self.commands.push(MultiVenueCommand::Cancel {
                        client_order_id,
                        key,
                    });
                    self.scheduler.schedule(
                        send_ns.saturating_add_ns(delay),
                        SimEventPayload::VenueOrderArrival {
                            command_index: cancel_idx,
                        },
                    );
                    let next_cid = self.alloc_client_oid();
                    self.order_routes.insert(next_cid, key);
                    let sub_idx = self.commands.len() as u64;
                    self.commands.push(MultiVenueCommand::Submit {
                        client_order_id: next_cid,
                        key,
                        side: existing.side,
                        order_type: OrderType::Limit {
                            limit_price: new_limit_price.unwrap_or(existing.price),
                        },
                        qty: new_qty.unwrap_or(existing.queue.our_leaves_qty),
                        tif: existing.tif,
                        flags: OrderFlags::default(),
                    });
                    self.scheduler.schedule(
                        send_ns.saturating_add_ns(delay.saturating_add(1)),
                        SimEventPayload::VenueOrderArrival {
                            command_index: sub_idx,
                        },
                    );
                }
                OrderCommand::SubmitContingent {
                    venue,
                    symbol,
                    side,
                    trigger_price,
                    limit_price,
                    qty,
                    tif,
                    ..
                } => {
                    let key = VenueSymbolKey { venue, symbol };
                    let Some(latency) = self.books.get(&key).map(|inst| inst.config.latency) else {
                        continue;
                    };
                    let cid = self.alloc_client_oid();
                    let delay = latency.sample_entry_delay(&mut self.rng);
                    self.order_routes.insert(cid, key);
                    let idx = self.commands.len() as u64;
                    self.commands.push(MultiVenueCommand::Submit {
                        client_order_id: cid,
                        key,
                        side,
                        order_type: OrderType::Limit {
                            limit_price: limit_price.unwrap_or(trigger_price),
                        },
                        qty,
                        tif,
                        flags: OrderFlags::default(),
                    });
                    self.scheduler.schedule(
                        send_ns.saturating_add_ns(delay),
                        SimEventPayload::VenueOrderArrival { command_index: idx },
                    );
                }
                OrderCommand::SubmitBracket {
                    venue,
                    symbol,
                    entry_side,
                    entry_limit_price,
                    take_profit_price,
                    qty,
                    ..
                } => {
                    let key = VenueSymbolKey { venue, symbol };
                    let Some(latency) = self.books.get(&key).map(|inst| inst.config.latency) else {
                        continue;
                    };
                    let cid = self.alloc_client_oid();
                    let delay = latency.sample_entry_delay(&mut self.rng);
                    self.order_routes.insert(cid, key);
                    let idx = self.commands.len() as u64;
                    self.commands.push(MultiVenueCommand::Submit {
                        client_order_id: cid,
                        key,
                        side: entry_side,
                        order_type: entry_limit_price
                            .map_or(OrderType::Market, |limit_price| OrderType::Limit {
                                limit_price,
                            }),
                        qty,
                        tif: TimeInForce::Gtc,
                        flags: OrderFlags::default(),
                    });
                    self.scheduler.schedule(
                        send_ns.saturating_add_ns(delay),
                        SimEventPayload::VenueOrderArrival { command_index: idx },
                    );
                    let tp_cid = self.alloc_client_oid();
                    self.order_routes.insert(tp_cid, key);
                    let tp_idx = self.commands.len() as u64;
                    self.commands.push(MultiVenueCommand::Submit {
                        client_order_id: tp_cid,
                        key,
                        side: entry_side.opposite(),
                        order_type: OrderType::Limit {
                            limit_price: take_profit_price,
                        },
                        qty,
                        tif: TimeInForce::Gtc,
                        flags: OrderFlags {
                            post_only: true,
                            post_only_slide: false,
                            display_qty: None,
                        },
                    });
                    self.scheduler.schedule(
                        send_ns.saturating_add_ns(delay.saturating_add(1)),
                        SimEventPayload::VenueOrderArrival {
                            command_index: tp_idx,
                        },
                    );
                }
            }
        }
    }

    fn rest_passive_order(&mut self, params: RestOrderParams) {
        let Some(inst) = self.books.get_mut(&params.key) else {
            return;
        };
        if let TimeInForce::Gtd { expire_ns } = params.tif
            && expire_ns <= params.venue_ns.0
        {
            self.closed_orders.insert(params.client_order_id, true);
            self.enqueue_ack(
                params.venue_ns,
                params.key,
                SimulatedOrderAck::Canceled {
                    client_order_id: params.client_order_id,
                    canceled_qty: params.qty,
                    delivered_ns: params.delivered_ns,
                },
            );
            return;
        }
        let mut depth = [BookLevel::default(); 32];
        let n = inst.book.depth_levels(params.side, &mut depth);
        let ahead = depth[..n]
            .iter()
            .find(|l| l.price == params.price)
            .map_or(LotQty::ZERO, |l| l.total_qty);
        inst.passive_orders.insert(
            params.client_order_id,
            RestingVenueOrder {
                side: params.side,
                price: params.price,
                flags: params.flags,
                tif: params.tif,
                queue: RestingQueuePosition {
                    qty_ahead: ahead,
                    our_leaves_qty: params.qty,
                    qty_behind: LotQty::ZERO,
                },
            },
        );
        if params.emit_accept {
            self.enqueue_ack(
                params.venue_ns,
                params.key,
                SimulatedOrderAck::Accepted {
                    client_order_id: params.client_order_id,
                    delivered_ns: params.delivered_ns,
                },
            );
        }
    }

    fn handle_venue_command(&mut self, venue_ns: UnixNanos, cmd: MultiVenueCommand) {
        match cmd {
            MultiVenueCommand::SubmitTrigger {
                client_order_id,
                key,
                side,
                qty,
                condition,
                tif,
            } => {
                let vid = self.alloc_venue_oid();
                let Some(inst) = self.books.get_mut(&key) else {
                    return;
                };
                let ack_delay = inst.config.latency.sample_ack_delay(&mut self.rng);
                let delivered_ns = venue_ns.saturating_add_ns(ack_delay);
                let ref_px = inst
                    .book
                    .top_of_book()
                    .map_or(PriceTicks(1), |bbo| PriceTicks(bbo.mid_ticks() as i64));
                if inst
                    .triggers
                    .submit_contingent(
                        ContingentOrder {
                            order_id: vid,
                            account_id: AccountId(1),
                            side,
                            qty,
                            condition,
                            tif,
                            flags: OrderFlags::default(),
                            stp: SelfTradePrevention::None,
                        },
                        ref_px,
                    )
                    .is_ok()
                {
                    self.trigger_id_map
                        .insert(vid, (client_order_id, key, side));
                    self.enqueue_ack(
                        venue_ns,
                        key,
                        SimulatedOrderAck::Accepted {
                            client_order_id,
                            delivered_ns,
                        },
                    );
                }
            }
            MultiVenueCommand::Submit {
                client_order_id,
                key,
                side,
                order_type,
                qty,
                tif,
                flags,
            } => {
                if qty.0 <= 0 {
                    return;
                }
                let (ack_delay, opp_touch, mid_px) = {
                    let Some(inst) = self.books.get(&key) else {
                        return;
                    };
                    let d = inst.config.latency.sample_ack_delay(&mut self.rng);
                    let opp = match side {
                        Side::Buy => inst.book.best_ask(),
                        Side::Sell => inst.book.best_bid(),
                    };
                    let mid = inst
                        .book
                        .top_of_book()
                        .map(|b| PriceTicks(b.mid_ticks() as i64));
                    (d, opp, mid)
                };
                let delivered_ns = venue_ns.saturating_add_ns(ack_delay);

                let effective_limit = match order_type {
                    OrderType::Limit { limit_price } => Some(limit_price),
                    OrderType::Market => None,
                    OrderType::MidpointPeg { limit_cap } => match (mid_px, limit_cap) {
                        (Some(m), Some(cap)) => Some(match side {
                            Side::Buy => PriceTicks(m.0.min(cap.0)),
                            Side::Sell => PriceTicks(m.0.max(cap.0)),
                        }),
                        (Some(m), None) => Some(m),
                        (None, cap) => cap,
                    },
                };

                let crosses = opp_touch.is_some_and(|opp| match effective_limit {
                    None => true,
                    Some(lim) => match side {
                        Side::Buy => lim >= opp.price,
                        Side::Sell => lim <= opp.price,
                    },
                });

                if crosses {
                    if flags.post_only {
                        if flags.post_only_slide
                            && let Some(opp) = opp_touch
                        {
                            let slid_px = match side {
                                Side::Buy => PriceTicks((opp.price.0 - 1).max(1)),
                                Side::Sell => PriceTicks(opp.price.0.saturating_add(1)),
                            };
                            self.rest_passive_order(RestOrderParams {
                                venue_ns,
                                delivered_ns,
                                key,
                                client_order_id,
                                side,
                                price: slid_px,
                                qty,
                                tif,
                                flags,
                                emit_accept: true,
                            });
                            return;
                        }
                        self.closed_orders.insert(client_order_id, true);
                        self.enqueue_ack(
                            venue_ns,
                            key,
                            SimulatedOrderAck::Canceled {
                                client_order_id,
                                canceled_qty: qty,
                                delivered_ns,
                            },
                        );
                        return;
                    }

                    if let Some(opp) = opp_touch {
                        if matches!(tif, TimeInForce::Fok) && opp.total_qty.0 < qty.0 {
                            self.closed_orders.insert(client_order_id, true);
                            self.enqueue_ack(
                                venue_ns,
                                key,
                                SimulatedOrderAck::Canceled {
                                    client_order_id,
                                    canceled_qty: qty,
                                    delivered_ns,
                                },
                            );
                            return;
                        }
                        let fill_qty = LotQty(qty.0.min(opp.total_qty.0));
                        self.record_fill(key, side, opp.price, fill_qty, LiquidityRole::Taker);
                        self.enqueue_ack(
                            venue_ns,
                            key,
                            SimulatedOrderAck::Accepted {
                                client_order_id,
                                delivered_ns,
                            },
                        );
                        self.enqueue_ack(
                            venue_ns,
                            key,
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
                        if rem <= 0 || matches!(tif, TimeInForce::Ioc | TimeInForce::Fok) {
                            self.closed_orders.insert(client_order_id, true);
                            if rem > 0 {
                                self.enqueue_ack(
                                    venue_ns,
                                    key,
                                    SimulatedOrderAck::Canceled {
                                        client_order_id,
                                        canceled_qty: LotQty(rem),
                                        delivered_ns,
                                    },
                                );
                            }
                            return;
                        }
                        if let Some(lim) = effective_limit {
                            self.rest_passive_order(RestOrderParams {
                                venue_ns,
                                delivered_ns,
                                key,
                                client_order_id,
                                side,
                                price: lim,
                                qty: LotQty(rem),
                                tif,
                                flags,
                                emit_accept: false,
                            });
                        }
                    }
                } else if matches!(tif, TimeInForce::Ioc | TimeInForce::Fok)
                    || effective_limit.is_none()
                {
                    self.closed_orders.insert(client_order_id, true);
                    self.enqueue_ack(
                        venue_ns,
                        key,
                        SimulatedOrderAck::Canceled {
                            client_order_id,
                            canceled_qty: qty,
                            delivered_ns,
                        },
                    );
                } else if let Some(lim) = effective_limit {
                    self.rest_passive_order(RestOrderParams {
                        venue_ns,
                        delivered_ns,
                        key,
                        client_order_id,
                        side,
                        price: lim,
                        qty,
                        tif,
                        flags,
                        emit_accept: true,
                    });
                }
            }
            MultiVenueCommand::Cancel {
                client_order_id,
                key,
            } => {
                let (removed_leaves, ack_delay) = {
                    let Some(inst) = self.books.get_mut(&key) else {
                        return;
                    };
                    let d = inst.config.latency.sample_ack_delay(&mut self.rng);
                    let leaves = inst
                        .passive_orders
                        .remove(&client_order_id)
                        .map(|r| r.queue.our_leaves_qty);
                    (leaves, d)
                };
                let delivered_ns = venue_ns.saturating_add_ns(ack_delay);
                if let Some(canceled_qty) = removed_leaves {
                    self.closed_orders.insert(client_order_id, true);
                    self.enqueue_ack(
                        venue_ns,
                        key,
                        SimulatedOrderAck::Canceled {
                            client_order_id,
                            canceled_qty,
                            delivered_ns,
                        },
                    );
                } else if self.closed_orders.contains_key(&client_order_id) {
                    self.cancel_rejects = self.cancel_rejects.saturating_add(1);
                    self.enqueue_ack(
                        venue_ns,
                        key,
                        SimulatedOrderAck::CancelRejectedAlreadyFilled {
                            client_order_id,
                            delivered_ns,
                        },
                    );
                }
            }
        }
    }

    fn process_exchange_market_event(&mut self, venue: VenueId, ev: &BookEvent) {
        let (symbol, venue_ns) = match *ev {
            BookEvent::AddOrder {
                symbol, timestamps, ..
            }
            | BookEvent::CancelOrder {
                symbol, timestamps, ..
            }
            | BookEvent::ExecuteOrder {
                symbol, timestamps, ..
            }
            | BookEvent::UpdateLevel {
                symbol, timestamps, ..
            } => (symbol, timestamps.ts_event),
            BookEvent::Clear { symbol } => (symbol, self.scheduler.now_ns()),
        };
        let key = VenueSymbolKey { venue, symbol };

        let mut pending_passive_fills = Vec::new();
        let mut expired_gtds = Vec::new();
        let mut trigger_fills = Vec::new();
        let mut feed_bbo_packet: Option<(UnixNanos, TopOfBook)> = None;
        let ack_delay = {
            let Some(inst) = self.books.get(&key) else {
                return;
            };
            inst.config.latency.sample_ack_delay(&mut self.rng)
        };
        let delivered_ns = venue_ns.saturating_add_ns(ack_delay);

        if let Some(inst) = self.books.get_mut(&key) {
            // 1. Sweep any expired resting GTD passive orders
            let due_cids: Vec<(ClientOrderId, LotQty)> = inst
                .passive_orders
                .iter()
                .filter_map(|(&cid, r)| match r.tif {
                    TimeInForce::Gtd { expire_ns } if expire_ns <= venue_ns.0 => {
                        Some((cid, r.queue.our_leaves_qty))
                    }
                    _ => None,
                })
                .collect();
            for (cid, leaves) in due_cids {
                inst.passive_orders.remove(&cid);
                expired_gtds.push((cid, leaves));
            }

            // 2. Advance passive FIFO/pro-rata queue states on incoming book event
            match *ev {
                BookEvent::AddOrder {
                    side, price, qty, ..
                } => {
                    for ord in inst.passive_orders.values_mut() {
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
                    if let Some(node) = inst.book.get_order(order_id) {
                        let model = inst.config.queue_model;
                        for ord in inst.passive_orders.values_mut() {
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
                    ..
                } => {
                    let target_px = if price.0 != 0 {
                        Some(price)
                    } else {
                        inst.book.get_order(maker_order_id).map(|n| n.price)
                    };
                    if let Some(exec_px) = target_px {
                        let resting_side = aggressor_side.opposite();
                        let mut completed = Vec::new();
                        for (&cid, ord) in &mut inst.passive_orders {
                            let eligible = match resting_side {
                                Side::Buy => ord.side == Side::Buy && ord.price >= exec_px,
                                Side::Sell => ord.side == Side::Sell && ord.price <= exec_px,
                            };
                            if eligible {
                                let filled = if ord.price != exec_px {
                                    let all = ord.queue.our_leaves_qty;
                                    ord.queue.qty_ahead = LotQty::ZERO;
                                    ord.queue.our_leaves_qty = LotQty::ZERO;
                                    all
                                } else {
                                    ord.queue.on_level_trade(qty)
                                };
                                if filled.0 > 0 {
                                    pending_passive_fills.push((cid, ord.side, ord.price, filled));
                                }
                                if ord.queue.our_leaves_qty.0 <= 0 {
                                    completed.push(cid);
                                } else if let Some(disp) = ord.flags.display_qty
                                    && disp.0 > 0
                                {
                                    // Iceberg replenishment moves behind existing level liquidity
                                    let behind = ord.queue.qty_behind;
                                    ord.queue.qty_ahead =
                                        LotQty(ord.queue.qty_ahead.0.saturating_add(behind.0));
                                    ord.queue.qty_behind = LotQty::ZERO;
                                }
                            }
                        }
                        for cid in completed {
                            inst.passive_orders.remove(&cid);
                            self.closed_orders.insert(cid, true);
                        }
                    }
                }
                BookEvent::UpdateLevel { .. } | BookEvent::Clear { .. } => {}
            }

            // 3. Apply event to underlying L3 book & evaluate contingent triggers
            let _ = inst.book.apply_event(ev);
            if let Some(bbo) = inst.book.top_of_book() {
                let ref_px = PriceTicks(bbo.mid_ticks() as i64);
                if let Ok(acts) = inst.triggers.on_reference_price(
                    ref_px,
                    venue_ns,
                    &mut inst.book,
                    &mut inst.matcher,
                ) {
                    for act in acts {
                        if let Some(&(cid, tkey, side)) = self.trigger_id_map.get(&act.order_id) {
                            let fill_px =
                                act.fills.first().map_or(act.elected_at_price, |f| f.price);
                            let fqty = if act.outcome.filled_qty.0 > 0 {
                                act.outcome.filled_qty
                            } else {
                                // Fallback when synthetic book uses L2 levels without L3 contra IDs
                                match side {
                                    Side::Buy => bbo.ask.total_qty,
                                    Side::Sell => bbo.bid.total_qty,
                                }
                            };
                            if fqty.0 > 0 {
                                trigger_fills.push((cid, tkey, side, fill_px, fqty));
                            }
                        }
                    }
                }
                let md_delay = inst.config.latency.market_data_delay_ns;
                feed_bbo_packet = Some((venue_ns.saturating_add_ns(md_delay), bbo));
            }
        }

        for (cid, leaves) in expired_gtds {
            self.closed_orders.insert(cid, true);
            self.enqueue_ack(
                venue_ns,
                key,
                SimulatedOrderAck::Canceled {
                    client_order_id: cid,
                    canceled_qty: leaves,
                    delivered_ns,
                },
            );
        }
        for (cid, s, px, fqty) in pending_passive_fills {
            self.record_fill(key, s, px, fqty, LiquidityRole::Maker);
            self.enqueue_ack(
                venue_ns,
                key,
                SimulatedOrderAck::Fill {
                    client_order_id: cid,
                    side: s,
                    price: px,
                    qty: fqty,
                    role: LiquidityRole::Maker,
                    exchange_match_ns: venue_ns,
                    delivered_ns,
                },
            );
        }
        for (cid, tkey, s, px, fqty) in trigger_fills {
            self.closed_orders.insert(cid, true);
            self.record_fill(tkey, s, px, fqty, LiquidityRole::Taker);
            self.enqueue_ack(
                venue_ns,
                tkey,
                SimulatedOrderAck::Fill {
                    client_order_id: cid,
                    side: s,
                    price: px,
                    qty: fqty,
                    role: LiquidityRole::Taker,
                    exchange_match_ns: venue_ns,
                    delivered_ns,
                },
            );
        }
        if let Some((strategy_view_ns, bbo)) = feed_bbo_packet {
            let pkt_idx = self.packets.len() as u64;
            self.packets
                .push(InternalSimPacket::StrategyFeedView { venue, symbol, bbo });
            self.scheduler.schedule(
                strategy_view_ns,
                SimEventPayload::MarketFeedArrival {
                    packet_index: pkt_idx,
                },
            );
        }
    }

    /// Replays `feed_events` across all registered venues on one nanosecond causal timeline,
    /// invoking `strategy` callbacks reactively in closed loop.
    ///
    /// # Errors
    ///
    /// Propagates validation errors if an unregistered `(venue, symbol)` is referenced.
    pub fn run_reactive<S: Strategy>(
        &mut self,
        strategy: &mut S,
        feed_events: &[MultiVenueFeedEvent],
    ) -> Result<MultiVenueReplayResult> {
        for (idx, item) in feed_events.iter().enumerate() {
            let ts = match item.event {
                BookEvent::AddOrder { timestamps, .. }
                | BookEvent::CancelOrder { timestamps, .. }
                | BookEvent::ExecuteOrder { timestamps, .. }
                | BookEvent::UpdateLevel { timestamps, .. } => timestamps.ts_event,
                BookEvent::Clear { .. } => self.scheduler.now_ns(),
            };
            let pkt_idx = self.packets.len() as u64;
            self.packets
                .push(InternalSimPacket::ExchangeMarketEvent { feed_index: idx });
            self.scheduler.schedule(
                ts,
                SimEventPayload::MarketFeedArrival {
                    packet_index: pkt_idx,
                },
            );
        }

        let mut processed = 0_u64;
        while let Some(sim_ev) = self.scheduler.pop_next() {
            match sim_ev.payload {
                SimEventPayload::MarketFeedArrival { packet_index } => {
                    if let Some(&pkt) = self.packets.get(packet_index as usize) {
                        match pkt {
                            InternalSimPacket::ExchangeMarketEvent { feed_index } => {
                                if let Some(fev) = feed_events.get(feed_index) {
                                    self.process_exchange_market_event(fev.venue, &fev.event);
                                    processed = processed.saturating_add(1);
                                }
                            }
                            InternalSimPacket::StrategyFeedView { venue, symbol, bbo } => {
                                let mut ctx = ReactiveStrategyCtx {
                                    now_ns: sim_ev.timestamp_ns,
                                    inventory_by_venue: &self.inventory_by_venue,
                                    emitted: Vec::new(),
                                };
                                strategy.on_venue_book_top(&mut ctx, venue, symbol, bbo);
                                self.dispatch_strategy_commands(sim_ev.timestamp_ns, ctx.emitted);
                            }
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
                        let mut ctx = ReactiveStrategyCtx {
                            now_ns: sim_ev.timestamp_ns,
                            inventory_by_venue: &self.inventory_by_venue,
                            emitted: Vec::new(),
                        };
                        match ack {
                            SimulatedOrderAck::Accepted {
                                client_order_id, ..
                            } => {
                                strategy.on_order_ack(&mut ctx, client_order_id);
                            }
                            SimulatedOrderAck::Fill {
                                client_order_id,
                                price,
                                qty,
                                ..
                            } => {
                                strategy.on_fill(&mut ctx, client_order_id, price, qty);
                            }
                            SimulatedOrderAck::CancelRejectedAlreadyFilled {
                                client_order_id,
                                ..
                            } => {
                                strategy.on_cancel_reject(&mut ctx, client_order_id);
                            }
                            SimulatedOrderAck::Canceled { .. } => {}
                        }
                        self.dispatch_strategy_commands(sim_ev.timestamp_ns, ctx.emitted);
                    }
                }
                SimEventPayload::TimerWakeup { .. } => {
                    let mut ctx = ReactiveStrategyCtx {
                        now_ns: sim_ev.timestamp_ns,
                        inventory_by_venue: &self.inventory_by_venue,
                        emitted: Vec::new(),
                    };
                    strategy.on_timer(&mut ctx, sim_ev.timestamp_ns);
                    self.dispatch_strategy_commands(sim_ev.timestamp_ns, ctx.emitted);
                }
            }
        }

        let mut inventory_by_symbol = BTreeMap::new();
        let mut inventory_by_venue_lots = BTreeMap::new();

        for (&key, &qty_i64) in &self.inventory_by_venue {
            inventory_by_venue_lots.insert(key, LotQty(qty_i64));
            let sym_entry = inventory_by_symbol
                .entry(key.symbol)
                .or_insert(LotQty::ZERO);
            sym_entry.0 = sym_entry.0.saturating_add(qty_i64);
        }

        let mut mark_value = 0.0_f64;
        for (&sym, &net_lots) in &inventory_by_symbol {
            if net_lots.0 == 0 {
                continue;
            }
            let mut mid_sum = 0.0_f64;
            let mut mid_cnt = 0_u32;
            for (k, inst) in &self.books {
                if k.symbol == sym
                    && let Some(bbo) = inst.book.top_of_book()
                {
                    mid_sum += bbo.mid_ticks();
                    mid_cnt += 1;
                }
            }
            let mark_px = if mid_cnt > 0 {
                mid_sum / f64::from(mid_cnt)
            } else {
                self.last_fill_price_by_symbol
                    .get(&sym)
                    .copied()
                    .unwrap_or(0.0)
            };
            mark_value += (net_lots.0 as f64) * mark_px;
        }

        Ok(MultiVenueReplayResult {
            events_processed: processed,
            delivered_acks: self.delivered.clone(),
            inventory_by_symbol,
            inventory_by_venue: inventory_by_venue_lots,
            net_pnl_tick_lots: self.cash_tick_lots + mark_value - self.fee_tick_lots,
            cancel_reject_race_count: self.cancel_rejects,
        })
    }
}

#[cfg(test)]
mod tests {
    use stratyx_book::{BookEvent, MatchingAlgorithm, OrderFlags, TimeInForce, TopOfBook};
    use stratyx_core::{
        Bps, ClientOrderId, EventTimestamps, FeeSchedule, LotQty, PriceTicks, Result, Side,
        SymbolId, UnixNanos, VenueId, VenueOrderId,
    };
    use stratyx_oms::OrderType;
    use stratyx_strategy::{OrderCommand, Strategy, StrategyContext};

    use crate::{
        LatencyProfile, MultiVenueFeedEvent, MultiVenueSimulator, QueueDepletionModel,
        VenueEndpointConfig, VenueSymbolKey,
    };

    /// Cross-venue market-maker + latency-aware hedger:
    /// Posts passive bid on primary Venue A (`NASDAQ`); the instant a passive maker fill arrives
    /// at `on_fill`, fires an immediate aggressive IOC hedge sell to Venue B (`CME` / secondary lit)
    /// across geographic wire latency!
    struct CrossVenueMakerHedger {
        venue_maker: VenueId,
        venue_hedge: VenueId,
        symbol: SymbolId,
        quoted: bool,
        acks_seen: u32,
    }

    impl Strategy for CrossVenueMakerHedger {
        fn on_venue_book_top<C: StrategyContext>(
            &mut self,
            ctx: &mut C,
            venue: VenueId,
            symbol: SymbolId,
            bbo: TopOfBook,
        ) {
            if venue == self.venue_maker && !self.quoted {
                self.quoted = true;
                ctx.submit_command(OrderCommand::Submit {
                    venue: self.venue_maker,
                    symbol,
                    side: Side::Buy,
                    order_type: OrderType::Limit {
                        limit_price: bbo.bid.price,
                    },
                    qty: LotQty(40),
                    tif: TimeInForce::Gtc,
                    flags: OrderFlags {
                        post_only: true,
                        post_only_slide: true,
                        display_qty: None,
                    },
                });
            }
        }

        fn on_order_ack<C: StrategyContext>(&mut self, _ctx: &mut C, _cid: ClientOrderId) {
            self.acks_seen += 1;
        }

        fn on_fill<C: StrategyContext>(
            &mut self,
            ctx: &mut C,
            cid: ClientOrderId,
            _fill_price: PriceTicks,
            fill_qty: LotQty,
        ) {
            // cid == 1 is our passive maker bid on Venue A -> hedge immediately on Venue B!
            if cid == ClientOrderId(1) {
                ctx.submit_command(OrderCommand::Submit {
                    venue: self.venue_hedge,
                    symbol: self.symbol,
                    side: Side::Sell,
                    order_type: OrderType::Market,
                    qty: fill_qty,
                    tif: TimeInForce::Ioc,
                    flags: OrderFlags::default(),
                });
            }
        }
    }

    #[test]
    fn reactive_multi_venue_simulator_executes_passive_fill_and_cross_venue_ioc_hedge() -> Result<()>
    {
        let sym = SymbolId::new("BTCUSD")?;
        let venue_a = VenueId(1);
        let venue_b = VenueId(2);

        let mut sim = MultiVenueSimulator::new(UnixNanos(0), 99);
        // Venue A: colocated 10µs latency, -2 bps maker rebate
        sim.add_venue_book(
            venue_a,
            sym,
            VenueEndpointConfig {
                latency: LatencyProfile {
                    market_data_delay_ns: 10_000,
                    order_entry_delay_ns: 10_000,
                    order_ack_delay_ns: 10_000,
                    max_jitter_ns: 0,
                },
                fees: FeeSchedule {
                    maker_bps: Bps(-20),
                    taker_bps: Bps(50),
                },
                queue_model: QueueDepletionModel::ExactL3Fifo,
                matching: MatchingAlgorithm::PriceTimeFifo,
            },
        )?;
        // Venue B: remote Tokyo->Chicago 4ms geographic latency, +3 bps taker fee
        sim.add_venue_book(
            venue_b,
            sym,
            VenueEndpointConfig {
                latency: LatencyProfile {
                    market_data_delay_ns: 4_000_000,
                    order_entry_delay_ns: 4_000_000,
                    order_ack_delay_ns: 4_000_000,
                    max_jitter_ns: 0,
                },
                fees: FeeSchedule {
                    maker_bps: Bps(0),
                    taker_bps: Bps(30),
                },
                queue_model: QueueDepletionModel::ExactL3Fifo,
                matching: MatchingAlgorithm::PriceTimeFifo,
            },
        )?;

        let ts = |t| EventTimestamps {
            ts_event: UnixNanos(t),
            ts_wire: UnixNanos(t),
            ts_local: UnixNanos(t),
        };
        let feed = [
            // Venue A initial BBO: 50_000 / 50_010 (50 lots)
            MultiVenueFeedEvent {
                venue: venue_a,
                event: BookEvent::AddOrder {
                    symbol: sym,
                    order_id: VenueOrderId(1),
                    side: Side::Buy,
                    price: PriceTicks(50_000),
                    qty: LotQty(50),
                    timestamps: ts(1_000),
                },
            },
            MultiVenueFeedEvent {
                venue: venue_a,
                event: BookEvent::AddOrder {
                    symbol: sym,
                    order_id: VenueOrderId(2),
                    side: Side::Sell,
                    price: PriceTicks(50_010),
                    qty: LotQty(50),
                    timestamps: ts(2_000),
                },
            },
            // Venue B initial BBO: higher bid at 50_020 / 50_030!
            MultiVenueFeedEvent {
                venue: venue_b,
                event: BookEvent::AddOrder {
                    symbol: sym,
                    order_id: VenueOrderId(3),
                    side: Side::Buy,
                    price: PriceTicks(50_020),
                    qty: LotQty(100),
                    timestamps: ts(3_000),
                },
            },
            MultiVenueFeedEvent {
                venue: venue_b,
                event: BookEvent::AddOrder {
                    symbol: sym,
                    order_id: VenueOrderId(4),
                    side: Side::Sell,
                    price: PriceTicks(50_030),
                    qty: LotQty(100),
                    timestamps: ts(4_000),
                },
            },
            // At t=200_000ns (well after our Venue A passive bid rested at t=22_000ns),
            // a 90-lot sell sweep on Venue A clears the 50 lots ahead + our 40 passive lots!
            MultiVenueFeedEvent {
                venue: venue_a,
                event: BookEvent::ExecuteOrder {
                    symbol: sym,
                    maker_order_id: VenueOrderId(1),
                    aggressor_side: Side::Sell,
                    price: PriceTicks(50_000),
                    qty: LotQty(90),
                    timestamps: ts(200_000),
                },
            },
        ];

        let mut strat = CrossVenueMakerHedger {
            venue_maker: venue_a,
            venue_hedge: venue_b,
            symbol: sym,
            quoted: false,
            acks_seen: 0,
        };
        let res = sim.run_reactive(&mut strat, &feed)?;

        // Net symbol inventory across Venue A (+40) and Venue B (-40) is flat 0!
        assert_eq!(res.inventory_by_symbol.get(&sym), Some(&LotQty(0)));
        assert_eq!(
            res.inventory_by_venue.get(&VenueSymbolKey {
                venue: venue_a,
                symbol: sym
            }),
            Some(&LotQty(40))
        );
        assert_eq!(
            res.inventory_by_venue.get(&VenueSymbolKey {
                venue: venue_b,
                symbol: sym
            }),
            Some(&LotQty(-40))
        );
        // Bought 40 @ 50_000 (-2 bps maker rebate = +400) and sold 40 @ 50_020 (+800 gross - 3 bps taker fee 600.24 = +599.76 net)!
        assert!((res.net_pnl_tick_lots - 599.76).abs() < 1e-6);
        assert_eq!(strat.acks_seen, 2);
        Ok(())
    }
}
