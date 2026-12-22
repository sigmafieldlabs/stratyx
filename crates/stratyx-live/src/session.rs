//! Unified live/paper execution session runner (`LiveEngineRunner`, `LV01`) enforcing synchronous
//! pre-trade risk (`15c3-5` + `OTR` + `DuplicateLoop` + `KillSwitch` + `OrderRateLimiter`),
//! startup position/order reconciliation, `OCO` lifecycle management, and `Cancel-On-Disconnect`.

use stratyx_book::BookEvent;
use stratyx_core::{Error, PriceTicks, Result, Side, SymbolId, TickScale, UnixNanos, VenueOrderId};
use stratyx_oms::{
    AccountLedger, DuplicateLoopGuard, KillSwitch, LimitOrderRiskInput, LotAccountingMethod,
    OmsGroupLink, OmsManager, Order, OrderType, OtrThrottle, PreTradeRiskGate, PreTradeRiskLimits,
    RiskRejectMask,
};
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
