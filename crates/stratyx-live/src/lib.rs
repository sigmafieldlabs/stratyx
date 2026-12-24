//! Live trading runtime (`P8`: `LV01`): unified `MarketDataFeed` & `ExecutionGateway` ports,
//! standard `WireTransport` (`TokioWsTransport`, `ReqwestRestClient`, `LoopbackWireTransport`),
//! institutional `FIX 4.2 / 4.4` session state machine (`FixExecutionAdapter`), safe-Rust bounded
//! `SpscEventBus` & `LatestSnapshotCell`, A/B sequence-gap & `Snapshot + Delta` order-book
//! synchronizer, `PaperVenueGateway`, and `LiveEngineRunner`.

pub mod audit;
pub mod bus;
pub mod fix_gateway;
pub mod gateway;
#[cfg(feature = "net")]
pub mod net_transport;
pub mod paper;
pub mod rate_limit;
pub mod recovery;
pub mod router;
pub mod session;
pub mod transport;

pub use audit::{AuditEventKind, AuditTick, TradingState, TradingStateSwitch};
pub use bus::{LatestSnapshotCell, SpscEventBus};
pub use fix_gateway::{
    AdapterEndpointConfig, AdapterEnvironment, FixExecutionAdapter, FixSessionState,
};
pub use gateway::{
    ConnectionHealth, ExecutionGateway, LiveExecutionReport, MarketDataFeed, VenueCapabilities,
};
#[cfg(feature = "net")]
pub use net_transport::{ReqwestRestClient, TokioWsConfig, TokioWsTransport};
pub use paper::PaperVenueGateway;
pub use rate_limit::OrderRateLimiter;
pub use recovery::{
    SequenceDecision, SequenceGapDetector, SnapshotDeltaSynchronizer, SnapshotSyncState,
};
pub use router::ExchangeRouter;
pub use session::{
    LiveEngineRunner, LiveSessionConfig, LiveStepSummary, LiveStrategySession,
    LiveStrategyStepReport, LiveTelemetrySnapshot,
};
pub use transport::{LoopbackWireTransport, WireTransport};

#[cfg(test)]
mod tests {
    use stratyx_book::{
        BookEvent, L2Book, MatchingAlgorithm, OrderFlags, SelfTradePrevention, TimeInForce,
    };
    use stratyx_core::{
        AccountId, Bps, ClientOrderId, EventTimestamps, LotQty, PriceTicks, Result, Side,
        StrategyId, SymbolId, TickScale, UnixNanos, VenueId, VenueOrderId,
    };
    use stratyx_oms::{
        LotAccountingMethod, OmsGroupLink, Order, OrderState, OrderType, PreTradeRiskLimits,
    };

    use crate::{
        LatestSnapshotCell, LiveEngineRunner, LiveSessionConfig, PaperVenueGateway,
        SnapshotDeltaSynchronizer, SnapshotSyncState, SpscEventBus,
    };

    #[test]
    fn event_bus_snapshot_delta_sync_and_live_paper_session_with_oco_and_cod_pass() -> Result<()> {
        // 1. Safe SPSC bus + LatestSnapshotCell
        let bus = SpscEventBus::<u64>::with_capacity(2)?;
        assert!(bus.try_push(10).is_ok());
        assert!(bus.try_push(20).is_ok());
        assert_eq!(bus.try_push(30), Err(30));
        assert_eq!(bus.try_pop(), Some(10));

        let cell = LatestSnapshotCell::new(PriceTicks(10_000));
        assert_eq!(cell.publish(PriceTicks(10_005)), 1);
        assert_eq!(cell.load(), Some((1, PriceTicks(10_005))));

        // 2. Snapshot + Queued-Delta L2 recovery
        let sym = SymbolId::new("BTCUSDT")?;
        let mut l2 = L2Book::new(sym);
        let mut sync = SnapshotDeltaSynchronizer::new(64)?;
        let ts = EventTimestamps {
            ts_event: UnixNanos(1_000),
            ts_wire: UnixNanos(1_000),
            ts_local: UnixNanos(1_000),
        };
        // Stale delta (99..=100) + bridging delta (101..=102) queued while awaiting REST snapshot@100
        let _ = sync.on_delta(
            &mut l2,
            99,
            100,
            BookEvent::UpdateLevel {
                symbol: sym,
                side: Side::Buy,
                price: PriceTicks(49_900),
                total_qty: LotQty(5),
                order_count: 1,
                timestamps: ts,
            },
        );
        let _ = sync.on_delta(
            &mut l2,
            101,
            102,
            BookEvent::UpdateLevel {
                symbol: sym,
                side: Side::Buy,
                price: PriceTicks(50_010),
                total_qty: LotQty(12),
                order_count: 2,
                timestamps: ts,
            },
        );
        let st = sync.apply_snapshot(
            &mut l2,
            100,
            &[(PriceTicks(50_000), LotQty(10))],
            &[(PriceTicks(50_020), LotQty(10))],
        );
        assert_eq!(st, SnapshotSyncState::Synchronized);
        assert_eq!(
            l2.top_of_book().map(|b| b.bid.price),
            Some(PriceTicks(50_010))
        );

        // 3. LiveEngineRunner over PaperVenueGateway (market feed + execution gateway)
        let mut paper_exec =
            PaperVenueGateway::new(VenueId(201), sym, MatchingAlgorithm::PriceTimeFifo)?;
        // Seed resting ask liquidity at 50_000
        paper_exec.push_market_event(
            BookEvent::AddOrder {
                symbol: sym,
                order_id: VenueOrderId(1),
                side: Side::Sell,
                price: PriceTicks(50_000),
                qty: LotQty(10),
                timestamps: ts,
            },
            UnixNanos(1_000),
        )?;
        let paper_feed =
            PaperVenueGateway::new(VenueId(201), sym, MatchingAlgorithm::PriceTimeFifo)?;

        let cfg = LiveSessionConfig {
            initial_cash: 1_000_000.0,
            lot_method: LotAccountingMethod::Fifo,
            tick_scale: TickScale::standard_decimals(2)?,
            risk_limits: PreTradeRiskLimits {
                max_order_qty: LotQty(100),
                max_position_qty: LotQty(500),
                price_collar_bps: Bps::from_whole_bps(200),
                max_drawdown_cash: 100_000.0,
            },
            max_otr: 15.0,
            otr_grace_orders: 10,
            loop_window_ns: 1_000_000,
            max_identical_orders_in_window: 3,
            rate_limit_burst: 50.0,
            rate_limit_per_sec: 100.0,
        };
        let mut runner = LiveEngineRunner::new(paper_feed, paper_exec, cfg, UnixNanos(0))?;
        runner.reconcile_startup_positions(&[(sym, Side::Buy, 1.0, 495.0)], UnixNanos(500))?;

        let make_order = |cid: u64, side: Side, px: i64, qty: i64| Order {
            client_order_id: ClientOrderId(cid),
            venue_order_id: None,
            strategy_id: StrategyId(1),
            account_id: AccountId(7),
            venue_id: VenueId(201),
            symbol: sym,
            side,
            order_type: OrderType::Limit {
                limit_price: PriceTicks(px),
            },
            tif: TimeInForce::Gtc,
            flags: OrderFlags::default(),
            stp: SelfTradePrevention::CancelNewest,
            original_qty: LotQty(qty),
            filled_qty: LotQty::ZERO,
            state: OrderState::New,
            created_ns: UnixNanos(2_000),
        };

        // Submit resting passive bid (#10) + OCO crossing buy (#11) -> #11 fills and auto-cancels #10!
        let _ = runner.submit_risk_checked_order(
            make_order(10, Side::Buy, 49_900, 5),
            None,
            PriceTicks(50_000),
            0.0,
            UnixNanos(2_000),
        )?;
        let _ = runner.submit_risk_checked_order(
            make_order(11, Side::Buy, 50_000, 5),
            Some(OmsGroupLink::OneCancelsOther {
                peer_order_id: ClientOrderId(10),
            }),
            PriceTicks(50_000),
            0.0,
            UnixNanos(2_100),
        )?;

        let step = runner.step_once(UnixNanos(2_200))?;
        assert_eq!(step.auto_cancels_dispatched, 1);

        // Submit another passive bid (#12) and test TradingState::ReduceOnly / Disabled + AuditTick stream + KillSwitch!
        let _ = runner.submit_risk_checked_order(
            make_order(12, Side::Buy, 49_850, 4),
            None,
            PriceTicks(50_000),
            0.0,
            UnixNanos(3_000),
        )?;
        runner.set_trading_state(crate::TradingState::Disabled, UnixNanos(3_100));
        assert!(
            runner
                .submit_risk_checked_order(
                    make_order(13, Side::Buy, 49_850, 1),
                    None,
                    PriceTicks(50_000),
                    0.0,
                    UnixNanos(3_200),
                )
                .is_err()
        );
        let canceled_cod = runner.trigger_kill_switch_and_cod()?;
        assert_eq!(canceled_cod, 1);
        assert!(runner.kill_switch().is_tripped());
        assert!(!runner.journal_bytes().is_empty());
        assert!(runner.audit_stream().len() >= 4);

        // Multi-venue ExchangeRouter multiplexing two distinct PaperVenueGateways
        let mut router = crate::ExchangeRouter::new();
        router.register_gateway(
            VenueId(201),
            Box::new(PaperVenueGateway::new(
                VenueId(201),
                sym,
                MatchingAlgorithm::PriceTimeFifo,
            )?),
        );
        router.register_gateway(
            VenueId(202),
            Box::new(PaperVenueGateway::new(
                VenueId(202),
                sym,
                MatchingAlgorithm::PriceTimeFifo,
            )?),
        );
        assert_eq!(router.venue_count(), 2);
        Ok(())
    }

    struct LiveTouchTaker;

    impl stratyx_strategy::Strategy for LiveTouchTaker {
        fn on_book_top<C: stratyx_strategy::StrategyContext>(
            &mut self,
            ctx: &mut C,
            symbol: SymbolId,
            bbo: stratyx_book::TopOfBook,
        ) {
            if ctx.position_lots(symbol).0 == 0 {
                ctx.submit_command(stratyx_strategy::OrderCommand::Submit {
                    venue: VenueId(201),
                    symbol,
                    side: Side::Buy,
                    order_type: OrderType::Limit {
                        limit_price: bbo.ask.price,
                    },
                    qty: LotQty(3),
                    tif: TimeInForce::Gtc,
                    flags: OrderFlags::default(),
                });
            }
        }
    }

    #[test]
    fn closed_loop_live_strategy_session_drives_strategy_over_paper_venue() -> Result<()> {
        let sym = SymbolId::new("AAPL")?;
        let ts = EventTimestamps {
            ts_event: UnixNanos(1_000),
            ts_wire: UnixNanos(1_000),
            ts_local: UnixNanos(1_000),
        };
        let mut feed = PaperVenueGateway::new(VenueId(201), sym, MatchingAlgorithm::PriceTimeFifo)?;
        let mut exec = PaperVenueGateway::new(VenueId(201), sym, MatchingAlgorithm::PriceTimeFifo)?;
        for gw in [&mut feed, &mut exec] {
            gw.push_market_event(
                BookEvent::AddOrder {
                    symbol: sym,
                    order_id: VenueOrderId(1),
                    side: Side::Buy,
                    price: PriceTicks(18_500),
                    qty: LotQty(20),
                    timestamps: ts,
                },
                UnixNanos(1_000),
            )?;
            gw.push_market_event(
                BookEvent::AddOrder {
                    symbol: sym,
                    order_id: VenueOrderId(2),
                    side: Side::Sell,
                    price: PriceTicks(18_505),
                    qty: LotQty(20),
                    timestamps: ts,
                },
                UnixNanos(1_000),
            )?;
        }
        let cfg = LiveSessionConfig {
            initial_cash: 250_000.0,
            lot_method: LotAccountingMethod::Fifo,
            tick_scale: TickScale::standard_decimals(2)?,
            risk_limits: PreTradeRiskLimits {
                max_order_qty: LotQty(50),
                max_position_qty: LotQty(200),
                price_collar_bps: Bps::from_whole_bps(300),
                max_drawdown_cash: 25_000.0,
            },
            max_otr: 20.0,
            otr_grace_orders: 10,
            loop_window_ns: 1_000_000,
            max_identical_orders_in_window: 3,
            rate_limit_burst: 50.0,
            rate_limit_per_sec: 100.0,
        };
        let mut session = crate::LiveStrategySession::new(
            StrategyId(9),
            AccountId(1),
            LiveTouchTaker,
            feed,
            exec,
            cfg,
            UnixNanos(0),
        )?;
        session.start(&[sym], UnixNanos(500))?;
        let r1 = session.step_once(UnixNanos(2_000))?;
        assert!(r1.orders_dispatched >= 1);
        let r2 = session.step_once(UnixNanos(3_000))?;
        assert!(r2.execution_reports_processed >= 1);
        let snap = session.telemetry_snapshot(UnixNanos(3_500));
        assert_eq!(snap.positions_lots.get("AAPL").copied(), Some(3));
        assert!(snap.unrealized_pnl.abs() < 5.0);
        let _ = session.emergency_kill_and_stop(UnixNanos(4_000))?;
        assert!(
            session
                .telemetry_snapshot(UnixNanos(4_100))
                .kill_switch_tripped
        );
        Ok(())
    }
}
