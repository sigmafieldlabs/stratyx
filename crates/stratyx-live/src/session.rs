//! Unified live/paper execution session runner (`LiveEngineRunner`, `LV01`) enforcing synchronous
//! pre-trade risk (`15c3-5` + `OTR` + `DuplicateLoop` + `KillSwitch` + `OrderRateLimiter`),
//! startup position/order reconciliation, `OCO` lifecycle management, and `Cancel-On-Disconnect`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use stratyx_book::{BookEvent, L3BookCapacity, L3SlabBook, SelfTradePrevention, TimeInForce};
use stratyx_core::{
    AccountId, ClientOrderId, Error, LotQty, PriceTicks, Result, Side, StrategyId, SymbolId,
    TickScale, UnixNanos, VenueOrderId,
};
use stratyx_data::{BarAggregator, BarSpec};
use stratyx_oms::{
    AccountLedger, DuplicateLoopGuard, KillSwitch, LimitOrderRiskInput, LotAccountingMethod,
    OmsGroupLink, OmsManager, Order, OrderState, OrderType, OtrThrottle, PreTradeRiskGate,
    PreTradeRiskLimits, RiskRejectMask,
};
use stratyx_strategy::{OrderCommand, Strategy, StrategyContext};
use stratyx_wire::append_journal_frame;

use crate::audit::{AuditEventKind, AuditTick, TradingState, TradingStateSwitch};
use crate::gateway::{ConnectionHealth, ExecutionGateway, LiveExecutionReport, MarketDataFeed};
use crate::rate_limit::OrderRateLimiter;

/// Configuration for [`LiveEngineRunner`].
#[derive(Debug, Clone, Copy)]
pub struct LiveSessionConfig {
    /// Initial account cash balance.
    pub initial_cash: f64,
    /// Tax/cost-basis lot accounting rule.
    pub lot_method: LotAccountingMethod,
    /// Tick-to-price conversion scale for cash ledger accounting.
    pub tick_scale: TickScale,
    /// Hard synchronous pre-trade risk limits.
    pub risk_limits: PreTradeRiskLimits,
    /// Maximum allowed Order-to-Trade Ratio (`OTR`).
    pub max_otr: f64,
    /// Initial OTR grace message allowance.
    pub otr_grace_orders: u64,
    /// Duplicate runaway-loop sliding window in nanoseconds.
    pub loop_window_ns: u64,
    /// Max identical orders allowed inside `loop_window_ns`.
    pub max_identical_orders_in_window: usize,
    /// Venue token-bucket burst capacity.
    pub rate_limit_burst: f64,
    /// Venue token-bucket sustained messages/sec.
    pub rate_limit_per_sec: f64,
}

/// Summary returned by a single non-blocking [`LiveEngineRunner::step_once`] poll cycle.
#[derive(Debug, Clone, Default)]
pub struct LiveStepSummary {
    /// Normalized market events drained in this cycle.
    pub market_events: Vec<BookEvent>,
    /// Execution reports reconciled into `OmsManager` & `AccountLedger`.
    pub execution_reports: Vec<LiveExecutionReport>,
    /// Number of auto-triggered `OCO` peer cancellations dispatched.
    pub auto_cancels_dispatched: usize,
}

/// Single-threaded deterministic live/paper session coordinator (`LV01`).
#[derive(Debug)]
pub struct LiveEngineRunner<F: MarketDataFeed, G: ExecutionGateway> {
    feed: F,
    gateway: G,
    oms: OmsManager,
    ledger: AccountLedger,
    tick_scale: TickScale,
    risk_gate: PreTradeRiskGate,
    kill_switch: KillSwitch,
    trading_state: TradingStateSwitch,
    otr: OtrThrottle,
    loop_guard: DuplicateLoopGuard,
    rate_limiter: OrderRateLimiter,
    journal_seq: u64,
    journal: Vec<u8>,
    audit_seq: u64,
    audit_ticks: Vec<AuditTick>,
}

impl<F: MarketDataFeed, G: ExecutionGateway> LiveEngineRunner<F, G> {
    /// Constructs a [`LiveEngineRunner`] around `feed` and `gateway`.
    ///
    /// # Errors
    ///
    /// Propagates ledger or rate-limiter configuration errors.
    pub fn new(feed: F, gateway: G, cfg: LiveSessionConfig, start_ns: UnixNanos) -> Result<Self> {
        let ledger = AccountLedger::new(cfg.initial_cash, cfg.lot_method)?;
        let rate_limiter =
            OrderRateLimiter::new(cfg.rate_limit_burst, cfg.rate_limit_per_sec, start_ns)?;
        Ok(Self {
            feed,
            gateway,
            oms: OmsManager::new(),
            ledger,
            tick_scale: cfg.tick_scale,
            risk_gate: PreTradeRiskGate::new(cfg.risk_limits),
            kill_switch: KillSwitch::new(),
            trading_state: TradingStateSwitch::new(TradingState::Enabled),
            otr: OtrThrottle::new(cfg.max_otr, cfg.otr_grace_orders),
            loop_guard: DuplicateLoopGuard::new(
                cfg.loop_window_ns,
                cfg.max_identical_orders_in_window,
            ),
            rate_limiter,
            journal_seq: 1,
            journal: Vec::with_capacity(4096),
            audit_seq: 1,
            audit_ticks: Vec::with_capacity(256),
        })
    }

    /// Immutable reference to the session [`OmsManager`].
    #[must_use]
    pub const fn oms(&self) -> &OmsManager {
        &self.oms
    }

    /// Immutable reference to the session [`AccountLedger`].
    #[must_use]
    pub const fn ledger(&self) -> &AccountLedger {
        &self.ledger
    }

    /// Immutable reference to the hardware-atomic [`KillSwitch`].
    #[must_use]
    pub const fn kill_switch(&self) -> &KillSwitch {
        &self.kill_switch
    }

    /// Mutable access to the underlying [`MarketDataFeed`].
    pub fn feed_mut(&mut self) -> &mut F {
        &mut self.feed
    }

    /// Mutable access to the underlying [`ExecutionGateway`].
    pub fn gateway_mut(&mut self) -> &mut G {
        &mut self.gateway
    }

    /// Recorded `STRX` binary audit journal bytes.
    #[must_use]
    pub fn journal_bytes(&self) -> &[u8] {
        &self.journal
    }

    /// Chronological causal [`AuditTick`] telemetry stream emitted during this session (`U6`).
    #[must_use]
    pub fn audit_stream(&self) -> &[AuditTick] {
        &self.audit_ticks
    }

    /// Lock-free operator [`TradingStateSwitch`] handle (`Enabled`, `ReduceOnly`, `Disabled`).
    #[must_use]
    pub const fn trading_state_switch(&self) -> &TradingStateSwitch {
        &self.trading_state
    }

    /// Transitions [`TradingState`] and records a causal [`AuditEventKind::TradingStateChanged`] tick.
    pub fn set_trading_state(&mut self, next: TradingState, now_ns: UnixNanos) {
        let prev = self.trading_state.set(next);
        if prev != next {
            self.push_audit(
                now_ns,
                AuditEventKind::TradingStateChanged {
                    from: prev,
                    to: next,
                },
            );
        }
    }

    /// Reconciles pre-existing exchange positions `(symbol, side, qty, avg_entry_price)` on startup
    /// before enabling live strategy trading.
    ///
    /// # Errors
    ///
    /// Propagates [`AccountLedger`] validation errors.
    pub fn reconcile_startup_positions(
        &mut self,
        positions: &[(SymbolId, Side, f64, f64)],
        now_ns: UnixNanos,
    ) -> Result<()> {
        for &(sym, side, qty, px) in positions {
            let _ = self.ledger.record_fill(sym, side, qty, px, 0.0, now_ns)?;
            let signed_lots = (qty.round() as i64).saturating_mul(side.sign());
            self.oms
                .seed_settled_position(sym, stratyx_core::LotQty(signed_lots));
        }
        Ok(())
    }

    /// Reconciles pre-existing working orders returned by exchange open-order snapshot on startup.
    ///
    /// # Errors
    ///
    /// Propagates [`OmsManager`] duplicate-ID errors.
    pub fn reconcile_open_orders(&mut self, open_orders: &[Order]) -> Result<()> {
        for ord in open_orders {
            self.oms.register_submitted(ord.clone(), None)?;
        }
        Ok(())
    }

    /// Synchronously evaluates all 5 pre-trade risk firewalls (`15c3-5`, `KillSwitch`, `OTR`,
    /// `DuplicateLoopGuard`, `OrderRateLimiter`) before dispatching `order` to `ExecutionGateway`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if any pre-trade risk firewall blocks the order.
    pub fn submit_risk_checked_order(
        &mut self,
        order: Order,
        group_link: Option<OmsGroupLink>,
        reference_price: PriceTicks,
        intraday_drawdown_cash: f64,
        now_ns: UnixNanos,
    ) -> Result<Option<VenueOrderId>> {
        if self.gateway.health() == ConnectionHealth::Disconnected {
            return Err(Error::invalid(
                "live_session.gateway_health",
                "gateway disconnected; order submission blocked",
            ));
        }

        let pos = self.oms.position(order.symbol);
        match self.trading_state.current() {
            TradingState::Disabled => {
                self.push_audit(
                    now_ns,
                    AuditEventKind::RiskEvaluated {
                        client_order_id: order.client_order_id,
                        symbol: order.symbol,
                        reject_mask: u32::MAX,
                        approved: false,
                    },
                );
                return Err(Error::invalid(
                    "live_session.trading_state",
                    "TradingState::Disabled blocks all new order submissions",
                ));
            }
            TradingState::ReduceOnly => {
                let cur_net = pos.net_qty.0;
                let proposed_net = cur_net.saturating_add(order.side.sign() * order.original_qty.0);
                if cur_net == 0
                    || proposed_net.unsigned_abs() >= cur_net.unsigned_abs()
                    || (cur_net > 0 && proposed_net < 0)
                    || (cur_net < 0 && proposed_net > 0)
                {
                    self.push_audit(
                        now_ns,
                        AuditEventKind::RiskEvaluated {
                            client_order_id: order.client_order_id,
                            symbol: order.symbol,
                            reject_mask: u32::MAX - 1,
                            approved: false,
                        },
                    );
                    return Err(Error::invalid(
                        "live_session.reduce_only",
                        "TradingState::ReduceOnly permits only position-reducing orders",
                    ));
                }
            }
            TradingState::Enabled => {}
        }

        let check_px = match order.order_type {
            OrderType::Limit { limit_price } => limit_price,
            OrderType::MidpointPeg { limit_cap } => limit_cap.unwrap_or(reference_price),
            OrderType::Market => reference_price,
        };

        let mask = self.risk_gate.check_limit_order(
            &self.kill_switch,
            &pos,
            &LimitOrderRiskInput {
                side: order.side,
                qty: order.original_qty,
                limit_price: check_px,
                reference_price,
                intraday_drawdown_cash,
            },
        );
        self.push_audit(
            now_ns,
            AuditEventKind::RiskEvaluated {
                client_order_id: order.client_order_id,
                symbol: order.symbol,
                reject_mask: mask.0,
                approved: mask.is_pass(),
            },
        );
        if !mask.is_pass() {
            self.log_journal(3, now_ns, &mask.0.to_le_bytes())?;
            return Err(Error::invalid(
                "pre_trade_risk",
                format!(
                    "15c3-5 pre-trade risk firewall rejected order (mask={:#x})",
                    mask.0
                ),
            ));
        }

        if !self.loop_guard.check_and_record(
            now_ns,
            order.symbol,
            order.side,
            check_px,
            order.original_qty,
        ) {
            self.kill_switch.trip();
            return Err(Error::invalid(
                "pre_trade_risk.duplicate_loop",
                format!(
                    "DuplicateLoopGuard tripped kill switch (mask={:#x})",
                    RiskRejectMask::DUPLICATE_RUNAWAY_LOOP
                ),
            ));
        }

        if !self.otr.try_record_order_message() {
            return Err(Error::invalid(
                "pre_trade_risk.otr",
                "MiFID II RTS 9 OTR throttle limit exceeded",
            ));
        }

        if !self.rate_limiter.try_acquire(now_ns, 1.0) {
            return Err(Error::invalid(
                "pre_trade_risk.rate_limit",
                "venue token-bucket order rate limit exceeded",
            ));
        }

        self.oms.register_submitted(order.clone(), group_link)?;
        let vid = self.gateway.submit_order(&order)?;
        self.push_audit(
            now_ns,
            AuditEventKind::OrderDispatched {
                client_order_id: order.client_order_id,
                venue_id: order.venue_id,
                symbol: order.symbol,
                side: order.side,
                qty: order.original_qty,
            },
        );
        if let Some(assigned) = vid {
            self.oms.on_acknowledged(order.client_order_id, assigned)?;
        }
        Ok(vid)
    }

    /// Runs one non-blocking event-loop step: drains normalized market events, reconciles inbound
    /// execution reports into `OmsManager` & `AccountLedger`, and dispatches `OCO` peer cancels.
    ///
    /// # Errors
    ///
    /// Propagates feed, gateway, or OMS errors.
    pub fn step_once(&mut self, now_ns: UnixNanos) -> Result<LiveStepSummary> {
        let mut summary = LiveStepSummary::default();
        while let Some(ev) = self.feed.poll_next_event()? {
            let sym = match ev {
                BookEvent::AddOrder { symbol, .. }
                | BookEvent::CancelOrder { symbol, .. }
                | BookEvent::ExecuteOrder { symbol, .. }
                | BookEvent::UpdateLevel { symbol, .. }
                | BookEvent::Clear { symbol } => symbol,
            };
            self.push_audit(now_ns, AuditEventKind::MarketTickObserved { symbol: sym });
            summary.market_events.push(ev);
        }
        while let Some(rep) = self.gateway.poll_execution_report()? {
            match &rep {
                LiveExecutionReport::Accepted {
                    client_order_id,
                    venue_order_id,
                    ..
                } => {
                    let _ = self.oms.on_acknowledged(*client_order_id, *venue_order_id);
                }
                LiveExecutionReport::Filled {
                    client_order_id,
                    symbol,
                    side,
                    fill_price,
                    fill_qty,
                    timestamp_ns,
                    ..
                } => {
                    self.otr.on_fill();
                    let px_float = self.tick_scale.ticks_to_price_f64(*fill_price);
                    let _ = self.ledger.record_fill(
                        *symbol,
                        *side,
                        fill_qty.0 as f64,
                        px_float,
                        0.0,
                        *timestamp_ns,
                    )?;
                    self.push_audit(
                        *timestamp_ns,
                        AuditEventKind::ExecutionReconciled {
                            client_order_id: *client_order_id,
                            realized_pnl_total: self.ledger.realized_trading_pnl(),
                            cash_balance: self.ledger.cash_balance(),
                        },
                    );
                    if let Ok(auto_cancels) = self.oms.on_fill(*client_order_id, *fill_qty) {
                        for peer_cid in auto_cancels {
                            self.gateway.cancel_order(peer_cid)?;
                            summary.auto_cancels_dispatched =
                                summary.auto_cancels_dispatched.saturating_add(1);
                        }
                    }
                }
                LiveExecutionReport::Canceled {
                    client_order_id, ..
                } => {
                    let _ = self.oms.on_canceled_or_rejected(*client_order_id, false);
                }
                LiveExecutionReport::Rejected {
                    client_order_id, ..
                } => {
                    let _ = self.oms.on_canceled_or_rejected(*client_order_id, true);
                }
            }
            summary.execution_reports.push(rep);
        }
        self.log_journal(5, now_ns, b"STEP")?;
        Ok(summary)
    }

    /// Trips the hardware-atomic [`KillSwitch`] and dispatches emergency `Cancel-On-Disconnect`
    /// across all working orders on the execution gateway.
    ///
    /// # Errors
    ///
    /// Propagates gateway mass-cancel errors.
    pub fn trigger_kill_switch_and_cod(&mut self) -> Result<usize> {
        self.kill_switch.trip();
        let _ = self.trading_state.set(TradingState::Disabled);
        let canceled = self.gateway.cancel_all_on_disconnect()?;
        self.push_audit(
            UnixNanos::ZERO,
            AuditEventKind::EmergencyKillSwitch {
                canceled_orders: canceled,
            },
        );
        Ok(canceled)
    }

    fn push_audit(&mut self, ts: UnixNanos, event: AuditEventKind) {
        let seq = self.audit_seq;
        self.audit_seq = self.audit_seq.saturating_add(1);
        self.audit_ticks.push(AuditTick {
            sequence: seq,
            timestamp_ns: ts,
            event,
        });
    }

    fn log_journal(&mut self, kind: u16, ts: UnixNanos, payload: &[u8]) -> Result<()> {
        let seq = self.journal_seq;
        self.journal_seq = self.journal_seq.saturating_add(1);
        let mut frame = [0_u8; 96];
        let n = append_journal_frame(&mut frame, kind, seq, ts, payload)?;
        self.journal.extend_from_slice(&frame[..n]);
        Ok(())
    }
}

/// Non-blocking UI/MCP telemetry snapshot emitted by [`LiveStrategySession`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct LiveTelemetrySnapshot {
    /// Snapshot timestamp in UNIX nanoseconds.
    pub timestamp_ns: UnixNanos,
    /// Strategy numeric ID.
    pub strategy_id: StrategyId,
    /// Account numeric ID.
    pub account_id: AccountId,
    /// Operator trading state (`Enabled`, `ReduceOnly`, `Disabled`).
    pub trading_state: TradingState,
    /// `true` if the hardware-atomic kill switch has been tripped.
    pub kill_switch_tripped: bool,
    /// Live market-data feed session health.
    pub feed_health: ConnectionHealth,
    /// Live order-entry execution gateway session health.
    pub gateway_health: ConnectionHealth,
    /// Current cash balance in reporting currency.
    pub cash_balance: f64,
    /// Realized trading PnL in reporting currency.
    pub realized_pnl: f64,
    /// Mark-to-mid unrealized PnL across open positions.
    pub unrealized_pnl: f64,
    /// Net account equity (`cash + mark_value`).
    pub net_equity: f64,
    /// Intraday drawdown from session peak equity in currency units.
    pub intraday_drawdown_cash: f64,
    /// Total Strategy commands submitted in this session.
    pub orders_submitted: u64,
    /// Total Strategy orders rejected by pre-trade risk firewalls.
    pub risk_rejections: u64,
    /// Total execution fills reconciled.
    pub fills_reconciled: u64,
    /// Signed open positions in lots keyed by symbol string.
    pub positions_lots: BTreeMap<String, i64>,
    /// Latest BBO `(bid_price, ask_price)` in floating currency units keyed by symbol string.
    pub bbo_by_symbol: BTreeMap<String, (f64, f64)>,
}

/// Summary of one closed-loop [`LiveStrategySession::step_once`] execution cycle.
#[derive(Debug, Clone, Default)]
pub struct LiveStrategyStepReport {
    /// Number of market events processed.
    pub market_events_processed: usize,
    /// Number of streaming bars sealed and delivered to `Strategy::on_bar`.
    pub bars_sealed: usize,
    /// Number of execution reports reconciled and delivered to `Strategy` callbacks.
    pub execution_reports_processed: usize,
    /// Number of outbound strategy order commands approved & dispatched.
    pub orders_dispatched: usize,
    /// Number of outbound strategy order commands blocked by pre-trade risk gates.
    pub orders_rejected_by_risk: usize,
}

struct SessionEquityBreakdown {
    net_equity: f64,
    unrealized_pnl: f64,
    positions_lots: BTreeMap<String, i64>,
    bbo_by_symbol: BTreeMap<String, (f64, f64)>,
}

struct LiveStrategyCtx<'a> {
    now_ns: UnixNanos,
    cash: f64,
    oms: &'a OmsManager,
    commands: Vec<OrderCommand>,
}

impl StrategyContext for LiveStrategyCtx<'_> {
    fn now_ns(&self) -> UnixNanos {
        self.now_ns
    }

    fn submit_command(&mut self, command: OrderCommand) {
        self.commands.push(command);
    }

    fn position_lots(&self, symbol: SymbolId) -> LotQty {
        self.oms.position(symbol).net_qty
    }

    fn cash_balance(&self) -> f64 {
        self.cash
    }
}

/// Closed-loop live/paper strategy driver (`Phase 1A`, `Backtest == Paper == Live`) uniting any
/// [`Strategy`] implementation with [`LiveEngineRunner`], live per-symbol [`L3SlabBook`]s, streaming
/// 9-clock [`BarAggregator`]s, synchronous pre-trade risk firewalls, and `STRX` audit journaling.
pub struct LiveStrategySession<S: Strategy, F: MarketDataFeed, G: ExecutionGateway> {
    strategy_id: StrategyId,
    account_id: AccountId,
    strategy: S,
    runner: LiveEngineRunner<F, G>,
    books: BTreeMap<SymbolId, L3SlabBook>,
    aggregators: BTreeMap<SymbolId, BarAggregator>,
    bar_spec: Option<BarSpec>,
    working_by_symbol: BTreeMap<ClientOrderId, SymbolId>,
    next_client_oid: u64,
    initial_cash: f64,
    peak_equity: f64,
    orders_submitted: u64,
    risk_rejections: u64,
    fills_reconciled: u64,
}

impl<S: Strategy, F: MarketDataFeed, G: ExecutionGateway> core::fmt::Debug
    for LiveStrategySession<S, F, G>
{
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("LiveStrategySession")
            .field("strategy_id", &self.strategy_id)
            .field("account_id", &self.account_id)
            .field("orders_submitted", &self.orders_submitted)
            .field("risk_rejections", &self.risk_rejections)
            .field("fills_reconciled", &self.fills_reconciled)
            .finish()
    }
}

impl<S: Strategy, F: MarketDataFeed, G: ExecutionGateway> LiveStrategySession<S, F, G> {
    /// Creates a closed-loop [`LiveStrategySession`] wrapping `strategy`, `feed`, and `gateway`.
    ///
    /// # Errors
    ///
    /// Propagates [`LiveEngineRunner::new`] validation errors.
    pub fn new(
        strategy_id: StrategyId,
        account_id: AccountId,
        strategy: S,
        feed: F,
        gateway: G,
        cfg: LiveSessionConfig,
        start_ns: UnixNanos,
    ) -> Result<Self> {
        let initial_cash = cfg.initial_cash;
        let runner = LiveEngineRunner::new(feed, gateway, cfg, start_ns)?;
        Ok(Self {
            strategy_id,
            account_id,
            strategy,
            runner,
            books: BTreeMap::new(),
            aggregators: BTreeMap::new(),
            bar_spec: None,
            working_by_symbol: BTreeMap::new(),
            next_client_oid: 1,
            initial_cash,
            peak_equity: initial_cash,
            orders_submitted: 0,
            risk_rejections: 0,
            fills_reconciled: 0,
        })
    }

    /// Attaches an optional streaming 9-clock [`BarSpec`] (`Time`, `Tick`, `Volume`, `Dollar`,
    /// `Imbalance`, `Run`) so trade prints automatically seal into `Strategy::on_bar` callbacks.
    #[must_use]
    pub const fn with_bar_spec(mut self, spec: BarSpec) -> Self {
        self.bar_spec = Some(spec);
        self
    }

    /// Immutable access to the underlying [`LiveEngineRunner`].
    #[must_use]
    pub const fn runner(&self) -> &LiveEngineRunner<F, G> {
        &self.runner
    }

    /// Mutable access to the underlying [`LiveEngineRunner`].
    pub fn runner_mut(&mut self) -> &mut LiveEngineRunner<F, G> {
        &mut self.runner
    }

    /// Immutable access to the active [`Strategy`].
    #[must_use]
    pub const fn strategy(&self) -> &S {
        &self.strategy
    }

    /// Subscribes `symbols` on the market-data feed, initializes per-symbol order books &
    /// bar aggregators, and runs `Strategy::on_start`.
    ///
    /// # Errors
    ///
    /// Propagates feed subscription errors.
    pub fn start(&mut self, symbols: &[SymbolId], now_ns: UnixNanos) -> Result<()> {
        for &sym in symbols {
            self.runner.feed_mut().subscribe_book(sym)?;
            if let std::collections::btree_map::Entry::Vacant(entry) = self.books.entry(sym) {
                let b = L3SlabBook::with_capacity(sym, L3BookCapacity::default())?;
                entry.insert(b);
            }
            if let Some(spec) = self.bar_spec {
                self.aggregators
                    .entry(sym)
                    .or_insert_with(|| BarAggregator::new(sym, spec));
            }
        }
        let cmds = {
            let mut ctx = LiveStrategyCtx {
                now_ns,
                cash: self.runner.ledger().cash_balance(),
                oms: self.runner.oms(),
                commands: Vec::new(),
            };
            self.strategy.on_start(&mut ctx);
            ctx.commands
        };
        let mut rep = LiveStrategyStepReport::default();
        self.dispatch_commands(cmds, now_ns, &mut rep);
        Ok(())
    }

    /// Runs one deterministic poll cycle: updates live books & streaming bars, invokes all
    /// matching [`Strategy`] callbacks, and routes emitted [`OrderCommand`]s through the 5-stage
    /// pre-trade risk firewall.
    ///
    /// # Errors
    ///
    /// Propagates unrecoverable feed, gateway, or ledger errors (individual pre-trade risk order
    /// rejections are recorded cleanly in [`LiveStrategyStepReport::orders_rejected_by_risk`] and
    /// [`LiveEngineRunner::audit_stream`] without crashing the session!).
    pub fn step_once(&mut self, now_ns: UnixNanos) -> Result<LiveStrategyStepReport> {
        let step = self.runner.step_once(now_ns)?;
        let mut report = LiveStrategyStepReport {
            market_events_processed: step.market_events.len(),
            execution_reports_processed: step.execution_reports.len(),
            ..LiveStrategyStepReport::default()
        };

        // 1. Apply market events -> live L2 books + optional streaming 9-clock BarAggregators
        for ev in &step.market_events {
            let sym = match *ev {
                BookEvent::AddOrder { symbol, .. }
                | BookEvent::CancelOrder { symbol, .. }
                | BookEvent::ExecuteOrder { symbol, .. }
                | BookEvent::UpdateLevel { symbol, .. }
                | BookEvent::Clear { symbol } => symbol,
            };
            if let std::collections::btree_map::Entry::Vacant(entry) = self.books.entry(sym) {
                let b = L3SlabBook::with_capacity(sym, L3BookCapacity::default())?;
                entry.insert(b);
            }
            if let Some(book) = self.books.get_mut(&sym) {
                let _ = book.apply_event(ev);
            }

            if let BookEvent::ExecuteOrder {
                aggressor_side,
                price,
                qty,
                timestamps,
                ..
            } = *ev
            {
                let trade_cmds = {
                    let mut ctx = LiveStrategyCtx {
                        now_ns: timestamps.ts_event,
                        cash: self.runner.ledger().cash_balance(),
                        oms: self.runner.oms(),
                        commands: Vec::new(),
                    };
                    self.strategy
                        .on_trade(&mut ctx, sym, price, qty, aggressor_side);
                    ctx.commands
                };
                self.dispatch_commands(trade_cmds, now_ns, &mut report);

                if let Some(spec) = self.bar_spec {
                    let agg = self
                        .aggregators
                        .entry(sym)
                        .or_insert_with(|| BarAggregator::new(sym, spec));
                    if let Some(bar) = agg.on_trade(timestamps.ts_event, price, qty, aggressor_side)
                    {
                        report.bars_sealed = report.bars_sealed.saturating_add(1);
                        let bar_cmds = {
                            let mut ctx = LiveStrategyCtx {
                                now_ns: bar.close_ns,
                                cash: self.runner.ledger().cash_balance(),
                                oms: self.runner.oms(),
                                commands: Vec::new(),
                            };
                            self.strategy.on_bar(&mut ctx, &bar);
                            ctx.commands
                        };
                        self.dispatch_commands(bar_cmds, now_ns, &mut report);
                    }
                }
            }

            if let Some(bbo) = self.books.get(&sym).and_then(L3SlabBook::top_of_book) {
                let bbo_cmds = {
                    let mut ctx = LiveStrategyCtx {
                        now_ns,
                        cash: self.runner.ledger().cash_balance(),
                        oms: self.runner.oms(),
                        commands: Vec::new(),
                    };
                    self.strategy.on_book_top(&mut ctx, sym, bbo);
                    ctx.commands
                };
                self.dispatch_commands(bbo_cmds, now_ns, &mut report);
            }
        }

        // 2. Deliver reconciled execution reports back to `Strategy`
        for exec_rep in &step.execution_reports {
            let cmds = {
                let mut ctx = LiveStrategyCtx {
                    now_ns,
                    cash: self.runner.ledger().cash_balance(),
                    oms: self.runner.oms(),
                    commands: Vec::new(),
                };
                match *exec_rep {
                    LiveExecutionReport::Accepted {
                        client_order_id, ..
                    } => {
                        self.strategy.on_order_ack(&mut ctx, client_order_id);
                    }
                    LiveExecutionReport::Filled {
                        client_order_id,
                        fill_price,
                        fill_qty,
                        ..
                    } => {
                        self.fills_reconciled = self.fills_reconciled.saturating_add(1);
                        self.strategy
                            .on_fill(&mut ctx, client_order_id, fill_price, fill_qty);
                    }
                    LiveExecutionReport::Canceled {
                        client_order_id, ..
                    } => {
                        self.working_by_symbol.remove(&client_order_id);
                    }
                    LiveExecutionReport::Rejected {
                        client_order_id, ..
                    } => {
                        self.working_by_symbol.remove(&client_order_id);
                        self.strategy.on_cancel_reject(&mut ctx, client_order_id);
                    }
                }
                ctx.commands
            };
            self.dispatch_commands(cmds, now_ns, &mut report);
        }

        let snap_eq = self.compute_net_equity().net_equity;
        if snap_eq > self.peak_equity {
            self.peak_equity = snap_eq;
        }
        Ok(report)
    }

    /// Invokes `Strategy::on_timer` and dispatches any emitted order commands through risk gates.
    pub fn trigger_timer(&mut self, now_ns: UnixNanos) -> LiveStrategyStepReport {
        let mut rep = LiveStrategyStepReport::default();
        let cmds = {
            let mut ctx = LiveStrategyCtx {
                now_ns,
                cash: self.runner.ledger().cash_balance(),
                oms: self.runner.oms(),
                commands: Vec::new(),
            };
            self.strategy.on_timer(&mut ctx, now_ns);
            ctx.commands
        };
        self.dispatch_commands(cmds, now_ns, &mut rep);
        rep
    }

    /// Trips the hardware-atomic [`KillSwitch`], sets [`TradingState::Disabled`], cancels every
    /// working order on the gateway, and invokes `Strategy::on_stop`.
    ///
    /// # Errors
    ///
    /// Propagates gateway mass-cancel errors.
    pub fn emergency_kill_and_stop(&mut self, now_ns: UnixNanos) -> Result<usize> {
        let mut canceled = self.runner.trigger_kill_switch_and_cod()?;
        let active_cids: Vec<ClientOrderId> = self.working_by_symbol.keys().copied().collect();
        for cid in active_cids {
            if self.runner.gateway_mut().cancel_order(cid).is_ok() {
                canceled = canceled.saturating_add(1);
            }
            self.working_by_symbol.remove(&cid);
        }
        let mut ctx = LiveStrategyCtx {
            now_ns,
            cash: self.runner.ledger().cash_balance(),
            oms: self.runner.oms(),
            commands: Vec::new(),
        };
        self.strategy.on_stop(&mut ctx);
        Ok(canceled)
    }

    /// Captures a serializable [`LiveTelemetrySnapshot`] for non-blocking Desktop UI & MCP inspection.
    #[must_use]
    pub fn telemetry_snapshot(&self, now_ns: UnixNanos) -> LiveTelemetrySnapshot {
        let eq = self.compute_net_equity();
        let dd = (self.peak_equity - eq.net_equity).max(0.0);
        LiveTelemetrySnapshot {
            timestamp_ns: now_ns,
            strategy_id: self.strategy_id,
            account_id: self.account_id,
            trading_state: self.runner.trading_state_switch().current(),
            kill_switch_tripped: self.runner.kill_switch().is_tripped(),
            feed_health: self.runner.feed.health(),
            gateway_health: self.runner.gateway.health(),
            cash_balance: self.runner.ledger().cash_balance(),
            realized_pnl: self.runner.ledger().realized_trading_pnl(),
            unrealized_pnl: eq.unrealized_pnl,
            net_equity: eq.net_equity,
            intraday_drawdown_cash: dd,
            orders_submitted: self.orders_submitted,
            risk_rejections: self.risk_rejections,
            fills_reconciled: self.fills_reconciled,
            positions_lots: eq.positions_lots,
            bbo_by_symbol: eq.bbo_by_symbol,
        }
    }

    fn reference_ticks_for(&self, symbol: SymbolId, fallback: PriceTicks) -> PriceTicks {
        self.books
            .get(&symbol)
            .and_then(L3SlabBook::top_of_book)
            .map_or(fallback, |bbo| PriceTicks(bbo.mid_ticks().round() as i64))
    }

    fn compute_net_equity(&self) -> SessionEquityBreakdown {
        let cash = self.runner.ledger().cash_balance();
        let mut mark_val = 0.0_f64;
        let mut pos_map = BTreeMap::new();
        let mut bbo_map = BTreeMap::new();
        for (&sym, book) in &self.books {
            let lots = self.runner.oms().position(sym).net_qty.0;
            if lots != 0 {
                pos_map.insert(sym.to_string(), lots);
            }
            if let Some(bbo) = book.top_of_book() {
                let bid_f = self.runner.tick_scale.ticks_to_price_f64(bbo.bid.price);
                let ask_f = self.runner.tick_scale.ticks_to_price_f64(bbo.ask.price);
                let mid_f = 0.5 * (bid_f + ask_f);
                bbo_map.insert(sym.to_string(), (bid_f, ask_f));
                mark_val += (lots as f64) * mid_f;
            }
        }
        let net_eq = cash + mark_val;
        let unrealized = net_eq - self.initial_cash - self.runner.ledger().realized_trading_pnl();
        SessionEquityBreakdown {
            net_equity: net_eq,
            unrealized_pnl: unrealized,
            positions_lots: pos_map,
            bbo_by_symbol: bbo_map,
        }
    }

    fn alloc_cid(&mut self) -> ClientOrderId {
        let id = self.next_client_oid;
        self.next_client_oid = self.next_client_oid.saturating_add(1);
        ClientOrderId(id)
    }

    fn dispatch_commands(
        &mut self,
        commands: Vec<OrderCommand>,
        now_ns: UnixNanos,
        report: &mut LiveStrategyStepReport,
    ) {
        let dd_cash = (self.peak_equity - self.compute_net_equity().net_equity).max(0.0);
        let venue_default = self.runner.gateway.capabilities().venue_id;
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
                    let cid = self.alloc_cid();
                    let v_id = if venue.0 == 0 { venue_default } else { venue };
                    let fallback_px = match order_type {
                        OrderType::Limit { limit_price } => limit_price,
                        OrderType::MidpointPeg {
                            limit_cap: Some(px),
                        } => px,
                        OrderType::Market | OrderType::MidpointPeg { limit_cap: None } => {
                            PriceTicks(10_000)
                        }
                    };
                    let ref_px = self.reference_ticks_for(symbol, fallback_px);
                    let ord = Order {
                        client_order_id: cid,
                        venue_order_id: None,
                        strategy_id: self.strategy_id,
                        account_id: self.account_id,
                        venue_id: v_id,
                        symbol,
                        side,
                        order_type,
                        tif,
                        flags,
                        stp: SelfTradePrevention::CancelNewest,
                        original_qty: qty,
                        filled_qty: LotQty::ZERO,
                        state: OrderState::New,
                        created_ns: now_ns,
                    };
                    self.orders_submitted = self.orders_submitted.saturating_add(1);
                    if self
                        .runner
                        .submit_risk_checked_order(ord, None, ref_px, dd_cash, now_ns)
                        .is_ok()
                    {
                        self.working_by_symbol.insert(cid, symbol);
                        report.orders_dispatched = report.orders_dispatched.saturating_add(1);
                    } else {
                        self.risk_rejections = self.risk_rejections.saturating_add(1);
                        report.orders_rejected_by_risk =
                            report.orders_rejected_by_risk.saturating_add(1);
                    }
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
                    let cid = self.alloc_cid();
                    let v_id = if venue.0 == 0 { venue_default } else { venue };
                    let lpx = limit_price.unwrap_or(trigger_price);
                    let ref_px = self.reference_ticks_for(symbol, lpx);
                    let ord = Order {
                        client_order_id: cid,
                        venue_order_id: None,
                        strategy_id: self.strategy_id,
                        account_id: self.account_id,
                        venue_id: v_id,
                        symbol,
                        side,
                        order_type: OrderType::Limit { limit_price: lpx },
                        tif,
                        flags: stratyx_book::OrderFlags::default(),
                        stp: SelfTradePrevention::CancelNewest,
                        original_qty: qty,
                        filled_qty: LotQty::ZERO,
                        state: OrderState::New,
                        created_ns: now_ns,
                    };
                    self.orders_submitted = self.orders_submitted.saturating_add(1);
                    if self
                        .runner
                        .submit_risk_checked_order(ord, None, ref_px, dd_cash, now_ns)
                        .is_ok()
                    {
                        self.working_by_symbol.insert(cid, symbol);
                        report.orders_dispatched = report.orders_dispatched.saturating_add(1);
                    } else {
                        self.risk_rejections = self.risk_rejections.saturating_add(1);
                        report.orders_rejected_by_risk =
                            report.orders_rejected_by_risk.saturating_add(1);
                    }
                }
                OrderCommand::SubmitBracket {
                    venue,
                    symbol,
                    entry_side,
                    entry_limit_price,
                    take_profit_price,
                    stop_loss_price,
                    qty,
                } => {
                    let entry_cid = self.alloc_cid();
                    let tp_cid = self.alloc_cid();
                    let sl_cid = self.alloc_cid();
                    let v_id = if venue.0 == 0 { venue_default } else { venue };
                    let ref_px = self.reference_ticks_for(
                        symbol,
                        entry_limit_price.unwrap_or(take_profit_price),
                    );
                    let entry_ord = Order {
                        client_order_id: entry_cid,
                        venue_order_id: None,
                        strategy_id: self.strategy_id,
                        account_id: self.account_id,
                        venue_id: v_id,
                        symbol,
                        side: entry_side,
                        order_type: entry_limit_price.map_or(OrderType::Market, |limit_price| {
                            OrderType::Limit { limit_price }
                        }),
                        tif: TimeInForce::Gtc,
                        flags: stratyx_book::OrderFlags::default(),
                        stp: SelfTradePrevention::CancelNewest,
                        original_qty: qty,
                        filled_qty: LotQty::ZERO,
                        state: OrderState::New,
                        created_ns: now_ns,
                    };
                    let tp_ord = Order {
                        client_order_id: tp_cid,
                        venue_order_id: None,
                        strategy_id: self.strategy_id,
                        account_id: self.account_id,
                        venue_id: v_id,
                        symbol,
                        side: entry_side.opposite(),
                        order_type: OrderType::Limit {
                            limit_price: take_profit_price,
                        },
                        tif: TimeInForce::Gtc,
                        flags: stratyx_book::OrderFlags::default(),
                        stp: SelfTradePrevention::CancelNewest,
                        original_qty: qty,
                        filled_qty: LotQty::ZERO,
                        state: OrderState::New,
                        created_ns: now_ns,
                    };
                    let sl_ord = Order {
                        client_order_id: sl_cid,
                        venue_order_id: None,
                        strategy_id: self.strategy_id,
                        account_id: self.account_id,
                        venue_id: v_id,
                        symbol,
                        side: entry_side.opposite(),
                        order_type: OrderType::Limit {
                            limit_price: stop_loss_price,
                        },
                        tif: TimeInForce::Gtc,
                        flags: stratyx_book::OrderFlags::default(),
                        stp: SelfTradePrevention::CancelNewest,
                        original_qty: qty,
                        filled_qty: LotQty::ZERO,
                        state: OrderState::New,
                        created_ns: now_ns,
                    };
                    for (ord, link) in [
                        (entry_ord, None),
                        (
                            tp_ord,
                            Some(OmsGroupLink::OneCancelsOther {
                                peer_order_id: sl_cid,
                            }),
                        ),
                        (
                            sl_ord,
                            Some(OmsGroupLink::OneCancelsOther {
                                peer_order_id: tp_cid,
                            }),
                        ),
                    ] {
                        let cid = ord.client_order_id;
                        self.orders_submitted = self.orders_submitted.saturating_add(1);
                        if self
                            .runner
                            .submit_risk_checked_order(ord, link, ref_px, dd_cash, now_ns)
                            .is_ok()
                        {
                            self.working_by_symbol.insert(cid, symbol);
                            report.orders_dispatched = report.orders_dispatched.saturating_add(1);
                        } else {
                            self.risk_rejections = self.risk_rejections.saturating_add(1);
                            report.orders_rejected_by_risk =
                                report.orders_rejected_by_risk.saturating_add(1);
                        }
                    }
                }
                OrderCommand::Amend {
                    client_order_id, ..
                }
                | OrderCommand::Cancel { client_order_id } => {
                    let _ = self.runner.gateway_mut().cancel_order(client_order_id);
                    let _ = self
                        .runner
                        .oms
                        .on_canceled_or_rejected(client_order_id, false);
                    self.working_by_symbol.remove(&client_order_id);
                }
                OrderCommand::CancelAll { symbol } => {
                    let cids: Vec<ClientOrderId> = self
                        .working_by_symbol
                        .iter()
                        .filter(|&(_, &s)| symbol.is_none_or(|target| target == s))
                        .map(|(&cid, _)| cid)
                        .collect();
                    for cid in cids {
                        let _ = self.runner.gateway_mut().cancel_order(cid);
                        let _ = self.runner.oms.on_canceled_or_rejected(cid, false);
                        self.working_by_symbol.remove(&cid);
                    }
                }
            }
        }
    }
}
