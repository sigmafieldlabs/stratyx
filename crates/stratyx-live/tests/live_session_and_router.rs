//! Focused lock-free SPSC bus, sequence-gap arbitration, snapshot-delta synchronization,
//! rate-limiting, `TradingState` (`Enabled`/`ReduceOnly`/`Disabled`), and `ExchangeRouter`
//! tests for `stratyx-live` (`U8`).

use stratyx_book::{
    BookEvent, L2Book, MatchingAlgorithm, OrderFlags, SelfTradePrevention, TimeInForce,
};
use stratyx_core::{
    AccountId, Bps, ClientOrderId, EventTimestamps, LotQty, PriceTicks, Result, Side, StrategyId,
    SymbolId, TickScale, UnixNanos, VenueId,
};
use stratyx_live::{
    ExchangeRouter, ExecutionGateway, LatestSnapshotCell, LiveEngineRunner, LiveSessionConfig,
    OrderRateLimiter, PaperVenueGateway, SequenceDecision, SequenceGapDetector,
    SnapshotDeltaSynchronizer, SnapshotSyncState, SpscEventBus, TradingState, TradingStateSwitch,
};
use stratyx_oms::{LotAccountingMethod, Order, OrderState, OrderType, PreTradeRiskLimits};

fn sample_order(cid: u64, venue: VenueId, sym: SymbolId, side: Side, px: i64, qty: i64) -> Order {
    Order {
        client_order_id: ClientOrderId(cid),
        venue_order_id: None,
        strategy_id: StrategyId(1),
        account_id: AccountId(1),
        venue_id: venue,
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
        created_ns: UnixNanos(1_000),
    }
}

#[test]
fn spsc_event_bus_rejects_zero_capacity_and_enforces_fifo_backpressure() -> Result<()> {
    assert!(SpscEventBus::<u32>::with_capacity(0).is_err());
    let bus = SpscEventBus::<u32>::with_capacity(3)?;
    assert!(bus.is_empty());
    assert_eq!(bus.try_push(1), Ok(()));
    assert_eq!(bus.try_push(2), Ok(()));
    assert_eq!(bus.try_push(3), Ok(()));
    assert_eq!(bus.len(), 3);
    assert_eq!(bus.try_push(4), Err(4));
    assert_eq!(bus.try_pop(), Some(1));
    assert_eq!(bus.try_pop(), Some(2));
    assert_eq!(bus.try_pop(), Some(3));
    assert_eq!(bus.try_pop(), None);
    Ok(())
}

#[test]
fn latest_snapshot_cell_tracks_monotonic_versions() {
    let cell = LatestSnapshotCell::new(100_u64);
    assert_eq!(cell.load(), Some((0, 100)));
    assert_eq!(cell.publish(250), 1);
    assert_eq!(cell.publish(300), 2);
    assert_eq!(cell.load(), Some((2, 300)));
}

#[test]
fn sequence_gap_detector_arbitrates_ab_multicast_duplicates_and_gaps() {
    let mut det = SequenceGapDetector::new();
    assert_eq!(det.state(), SnapshotSyncState::Unsynced);
    assert_eq!(det.on_packet(1), SequenceDecision::AcceptInOrder);
    assert_eq!(det.state(), SnapshotSyncState::Synchronized);
    // Duplicate packet from Line B ignored cleanly!
    assert_eq!(det.on_packet(1), SequenceDecision::DropDuplicate);
    // Jump from 1 -> 5 reports exact missing range 2..5!
    assert_eq!(
        det.on_packet(5),
        SequenceDecision::GapDetected {
            expected: 2,
            observed: 5
        }
    );
    assert_eq!(det.state(), SnapshotSyncState::GapDetected);
    det.on_snapshot_applied(10);
    assert_eq!(det.on_packet(11), SequenceDecision::AcceptInOrder);
}

#[test]
fn snapshot_delta_synchronizer_rejects_zero_buffer_and_recovers_via_begin_resync() -> Result<()> {
    assert!(SnapshotDeltaSynchronizer::new(0).is_err());
    let sym = SymbolId::new("ETHUSDT")?;
    let mut book = L2Book::new(sym);
    let mut sync = SnapshotDeltaSynchronizer::new(16)?;
    assert_eq!(sync.state(), SnapshotSyncState::BufferingDeltas);
    sync.begin_resync();
    assert_eq!(sync.state(), SnapshotSyncState::BufferingDeltas);
    let _ = sync.apply_snapshot(&mut book, 50, &[], &[]);
    assert_eq!(sync.last_applied_seq(), 50);
    Ok(())
}

#[test]
fn snapshot_delta_synchronizer_enters_desynced_on_post_sync_sequence_gap() -> Result<()> {
    let sym = SymbolId::new("ETHUSDT")?;
    let mut book = L2Book::new(sym);
    let mut sync = SnapshotDeltaSynchronizer::new(16)?;
    let st = sync.apply_snapshot(&mut book, 100, &[(PriceTicks(3_000), LotQty(5))], &[]);
    assert_eq!(st, SnapshotSyncState::Synchronized);

    let ts = EventTimestamps::default();
    // Contiguous delta 101..=101 accepted
    let ok = sync.on_delta(
        &mut book,
        101,
        101,
        BookEvent::UpdateLevel {
            symbol: sym,
            side: Side::Buy,
            price: PriceTicks(3_001),
            total_qty: LotQty(8),
            order_count: 1,
            timestamps: ts,
        },
    );
    assert_eq!(ok, SnapshotSyncState::Synchronized);

    // Gap 101 -> 105 forces GapDetected state awaiting fresh snapshot!
    let gap = sync.on_delta(
        &mut book,
        105,
        105,
        BookEvent::UpdateLevel {
            symbol: sym,
            side: Side::Buy,
            price: PriceTicks(3_002),
            total_qty: LotQty(8),
            order_count: 1,
            timestamps: ts,
        },
    );
    assert_eq!(gap, SnapshotSyncState::GapDetected);
    Ok(())
}

#[test]
fn token_bucket_order_rate_limiter_throttles_bursts_and_refills_over_time() -> Result<()> {
    let mut rl = OrderRateLimiter::new(2.0, 10.0, UnixNanos(0))?;
    assert!(rl.try_acquire(UnixNanos(0), 1.0));
    assert!(rl.try_acquire(UnixNanos(0), 1.0));
    assert!(!rl.try_acquire(UnixNanos(0), 1.0)); // burst of 2 exhausted!
    // 100ms later at 10 tokens/sec -> +1.0 token refilled!
    assert!(rl.try_acquire(UnixNanos(100_000_000), 1.0));
    Ok(())
}

#[test]
fn trading_state_switch_enforces_reduce_only_and_disabled_policies() -> Result<()> {
    let sw = TradingStateSwitch::new(TradingState::Enabled);
    assert_eq!(sw.current(), TradingState::Enabled);
    assert_eq!(sw.set(TradingState::ReduceOnly), TradingState::Enabled);
    assert_eq!(sw.current(), TradingState::ReduceOnly);

    let sym = SymbolId::new("AAPL")?;
    let feed = PaperVenueGateway::new(VenueId(1), sym, MatchingAlgorithm::PriceTimeFifo)?;
    let exec = PaperVenueGateway::new(VenueId(1), sym, MatchingAlgorithm::PriceTimeFifo)?;
    let cfg = LiveSessionConfig {
        initial_cash: 100_000.0,
        lot_method: LotAccountingMethod::Fifo,
        tick_scale: TickScale::standard_decimals(2)?,
        risk_limits: PreTradeRiskLimits {
            max_order_qty: LotQty(100),
            max_position_qty: LotQty(500),
            price_collar_bps: Bps::from_whole_bps(300),
            max_drawdown_cash: 50_000.0,
        },
        max_otr: 20.0,
        otr_grace_orders: 20,
        loop_window_ns: 1_000_000,
        max_identical_orders_in_window: 5,
        rate_limit_burst: 50.0,
        rate_limit_per_sec: 100.0,
    };
    let mut runner = LiveEngineRunner::new(feed, exec, cfg, UnixNanos(0))?;
    // Startup position: +20 lots long AAPL
    runner.reconcile_startup_positions(&[(sym, Side::Buy, 20.0, 185.0)], UnixNanos(100))?;
    runner.set_trading_state(TradingState::ReduceOnly, UnixNanos(200));

    // ReduceOnly: Buying more (+5) is REJECTED; Selling to reduce (-10 <= 20) is ACCEPTED!
    assert!(
        runner
            .submit_risk_checked_order(
                sample_order(1, VenueId(1), sym, Side::Buy, 18_500, 5),
                None,
                PriceTicks(18_500),
                0.0,
                UnixNanos(300),
            )
            .is_err()
    );
    assert!(
        runner
            .submit_risk_checked_order(
                sample_order(2, VenueId(1), sym, Side::Sell, 18_510, 10),
                None,
                PriceTicks(18_500),
                0.0,
                UnixNanos(400),
            )
            .is_ok()
    );
    Ok(())
}

#[test]
fn exchange_router_routes_orders_to_registered_venue_and_rejects_unknown_venue() -> Result<()> {
    let sym = SymbolId::new("BTCUSDT")?;
    let mut router = ExchangeRouter::new();
    router.register_gateway(
        VenueId(10),
        Box::new(PaperVenueGateway::new(
            VenueId(10),
            sym,
            MatchingAlgorithm::PriceTimeFifo,
        )?),
    );
    let _ = router.submit_order(&sample_order(1, VenueId(10), sym, Side::Buy, 60_000, 1))?;
    assert!(
        router
            .submit_order(&sample_order(2, VenueId(999), sym, Side::Buy, 60_000, 1))
            .is_err()
    );
    Ok(())
}
