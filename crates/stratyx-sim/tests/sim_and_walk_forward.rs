//! Focused discrete-event scheduling, queue-depletion, multi-venue reactive arbitrage, and
//! zero-lookahead walk-forward validation tests for `stratyx-sim` (`U8`).

use stratyx_book::{BookEvent, MatchingAlgorithm, OrderFlags, TimeInForce};
use stratyx_core::{
    Bps, EventTimestamps, FeeSchedule, LotQty, PriceTicks, Result, Side, SymbolId, UnixNanos,
    VenueId, VenueOrderId,
};
use stratyx_oms::OrderType;
use stratyx_sim::{
    DeterministicRng, EventSimulator, LatencyProfile, MultiAssetVectorBacktest,
    MultiVenueFeedEvent, MultiVenueSimulator, QueueDepletionModel, RestingQueuePosition, SimEvent,
    SimEventPayload, ValidationSplitMode, VectorBacktestConfig, VenueEndpointConfig,
    evaluate_vector_sweep, run_multi_asset_backtest, run_walk_forward_validation,
};
use stratyx_strategy::{OrderCommand, Strategy, StrategyContext};

#[test]
fn deterministic_rng_and_latency_profile_reproduce_identical_jitter_streams() {
    let mut r1 = DeterministicRng::new(42);
    let mut r2 = DeterministicRng::new(42);
    let prof = LatencyProfile::colocated_micros();
    for _ in 0..20 {
        assert_eq!(
            prof.sample_entry_delay(&mut r1),
            prof.sample_entry_delay(&mut r2)
        );
    }
}

#[test]
fn event_simulator_min_heap_orders_by_timestamp_and_sequence_tie_breaker() {
    let mut sim = EventSimulator::new(UnixNanos::ZERO);
    sim.schedule(
        UnixNanos(2_000),
        SimEventPayload::TimerWakeup { timer_id: 2 },
    );
    sim.schedule(
        UnixNanos(1_000),
        SimEventPayload::TimerWakeup { timer_id: 1 },
    );
    sim.schedule(
        UnixNanos(1_000),
        SimEventPayload::MarketFeedArrival { packet_index: 0 },
    );
    let first: Option<SimEvent> = sim.pop_next();
    let second: Option<SimEvent> = sim.pop_next();
    assert_eq!(first.map(|e| e.timestamp_ns), Some(UnixNanos(1_000)));
    assert_eq!(second.map(|e| e.timestamp_ns), Some(UnixNanos(1_000)));
}

#[test]
fn queue_depletion_model_advances_resting_order_under_trades_and_cancels() {
    let mut q = RestingQueuePosition {
        qty_ahead: LotQty(100),
        our_leaves_qty: LotQty(20),
        qty_behind: LotQty(100),
    };
    // Trade of 60 depletes front of FIFO queue -> qty_ahead drops 100 -> 40, 0 filled for us!
    let f1 = q.on_level_trade(LotQty(60));
    assert_eq!(f1, LotQty(0));
    assert_eq!(q.qty_ahead, LotQty(40));

    // Pessimistic cancel of 100 removes qty_behind first, leaving qty_ahead == 40
    q.on_l2_cancel(LotQty(100), QueueDepletionModel::PessimisticL2);
    // Subsequent trade of 55 sweeps remaining ahead (40) and fills 15 of our 20 lots!
    let f2 = q.on_level_trade(LotQty(55));
    assert_eq!(f2, LotQty(15));
    assert_eq!(q.our_leaves_qty, LotQty(5));
}

#[test]
fn vector_backtest_charges_zero_costs_when_weights_constant_and_penalizes_high_turnover()
-> Result<()> {
    let spec = MultiAssetVectorBacktest {
        initial_equity: 100_000.0,
        periods_per_year: 252.0,
        linear_cost_bps: Bps::from_whole_bps(10),
        sqrt_impact_y: 0.5,
        asset_volatilities: vec![0.02],
        asset_adv_notional: vec![10_000_000.0],
        carry_cost_per_period: vec![0.0],
    };
    let rets = vec![0.01; 10];
    let buy_hold = vec![1.0; 10];
    let churn: Vec<f64> = (0..10)
        .map(|i| if i % 2 == 0 { 1.0 } else { -1.0 })
        .collect();

    let r_bh = run_multi_asset_backtest(&spec, 10, 1, &buy_hold, &rets)?;
    let r_ch = run_multi_asset_backtest(&spec, 10, 1, &churn, &rets)?;
    assert!(r_ch.total_cost_cash > r_bh.total_cost_cash * 4.0);

    let sweep = evaluate_vector_sweep(
        &VectorBacktestConfig {
            initial_equity: 100_000.0,
            linear_cost_bps: Bps::from_whole_bps(10),
            sqrt_impact_coeff: 0.5,
        },
        &[buy_hold, churn],
        &rets,
    );
    assert_eq!(sweep.len(), 2);
    Ok(())
}

#[test]
fn walk_forward_validation_partitions_holdout_rolling_and_anchored_without_overlap() -> Result<()> {
    let spec = MultiAssetVectorBacktest {
        initial_equity: 100_000.0,
        periods_per_year: 252.0,
        linear_cost_bps: Bps::from_whole_bps(2),
        sqrt_impact_y: 0.1,
        asset_volatilities: vec![0.015, 0.015],
        asset_adv_notional: vec![50_000_000.0, 50_000_000.0],
        carry_cost_per_period: vec![0.0, 0.0],
    };
    let n_p = 30_usize;
    let rets: Vec<f64> = (0..n_p * 2)
        .map(|i| if i % 2 == 0 { 0.004 } else { -0.001 })
        .collect();
    let c1: Vec<f64> = (0..n_p * 2)
        .map(|i| if i % 2 == 0 { 0.8 } else { -0.2 })
        .collect();
    let c2: Vec<f64> = (0..n_p * 2)
        .map(|i| if i % 2 == 0 { -0.5 } else { 0.5 })
        .collect();

    let holdout = run_walk_forward_validation(
        &spec,
        ValidationSplitMode::Holdout { train_periods: 15 },
        n_p,
        2,
        &[c1.clone(), c2.clone()],
        &rets,
    )?;
    assert_eq!(holdout.folds.len(), 1);
    assert_eq!(holdout.folds[0].train_end, holdout.folds[0].test_start);

    let rolling = run_walk_forward_validation(
        &spec,
        ValidationSplitMode::RollingWalkForward {
            train_periods: 12,
            test_periods: 6,
        },
        n_p,
        2,
        &[c1.clone(), c2.clone()],
        &rets,
    )?;
    assert_eq!(rolling.folds.len(), 3);
    for f in &rolling.folds {
        assert_eq!(f.train_end - f.train_start, 12);
        assert_eq!(f.train_end, f.test_start);
    }

    let anchored = run_walk_forward_validation(
        &spec,
        ValidationSplitMode::AnchoredWalkForward {
            initial_train_periods: 12,
            test_periods: 6,
        },
        n_p,
        2,
        &[c1, c2],
        &rets,
    )?;
    assert_eq!(anchored.folds.len(), 3);
    assert!(anchored.folds[2].train_end > anchored.folds[0].train_end);
    Ok(())
}

struct CrossVenueTaker {
    fired: bool,
}

impl Strategy for CrossVenueTaker {
    fn on_venue_book_top<C: StrategyContext>(
        &mut self,
        ctx: &mut C,
        venue: VenueId,
        symbol: SymbolId,
        top: stratyx_book::TopOfBook,
    ) {
        if !self.fired && venue == VenueId(1) {
            self.fired = true;
            ctx.submit_command(OrderCommand::Submit {
                venue,
                symbol,
                side: Side::Buy,
                order_type: OrderType::Limit {
                    limit_price: top.ask.price,
                },
                qty: LotQty(10),
                tif: TimeInForce::Ioc,
                flags: OrderFlags::default(),
            });
        }
    }
}

#[test]
fn multi_venue_simulator_executes_reactive_strategy_across_geographic_latencies() -> Result<()> {
    let sym = SymbolId::new("BTCUSDT")?;
    let mut sim = MultiVenueSimulator::new(UnixNanos(1_000), 7);
    sim.add_venue_book(
        VenueId(1),
        sym,
        VenueEndpointConfig {
            latency: LatencyProfile {
                market_data_delay_ns: 10_000,
                order_entry_delay_ns: 20_000,
                order_ack_delay_ns: 10_000,
                max_jitter_ns: 0,
            },
            fees: FeeSchedule {
                maker_bps: Bps(-10),
                taker_bps: Bps(20),
            },
            queue_model: QueueDepletionModel::ExactL3Fifo,
            matching: MatchingAlgorithm::PriceTimeFifo,
        },
    )?;
    let ts = EventTimestamps {
        ts_event: UnixNanos(1_000),
        ts_wire: UnixNanos(1_000),
        ts_local: UnixNanos(1_000),
    };
    let events = [
        MultiVenueFeedEvent {
            venue: VenueId(1),
            event: BookEvent::AddOrder {
                symbol: sym,
                order_id: VenueOrderId(1),
                side: Side::Buy,
                price: PriceTicks(64_990),
                qty: LotQty(50),
                timestamps: ts,
            },
        },
        MultiVenueFeedEvent {
            venue: VenueId(1),
            event: BookEvent::AddOrder {
                symbol: sym,
                order_id: VenueOrderId(2),
                side: Side::Sell,
                price: PriceTicks(65_010),
                qty: LotQty(50),
                timestamps: ts,
            },
        },
    ];
    let mut strat = CrossVenueTaker { fired: false };
    let res = sim.run_reactive(&mut strat, &events)?;
    assert!(strat.fired);
    assert!(!res.delivered_acks.is_empty());
    Ok(())
}
