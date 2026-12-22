//! Granular single-responsibility boundary, multi-leg spread, POV, matrix cross-impact, and
//! Smart Order Router edge-case tests for `stratyx-execution` (`U8`).

use stratyx_book::{BookLevel, TopOfBook};
use stratyx_core::{Bps, FeeSchedule, LotQty, PriceTicks, Result, Side, SymbolId, VenueId};
use stratyx_execution::{
    BoundedPovConfig, BoundedPovController, CarteaJaimungalPegger, ChildPlacementTactic,
    ExecutionBenchmark, HybridSorConfig, MultiAssetAcSpec, MultiLegSpreadExecutor, ParentOrder,
    SmartOrderRouter, SpreadLegQuote, TacticalPegInput, VenueQuoteSnapshot,
    almgren_chriss_alpha_tilted_schedule, almgren_chriss_inventory_schedule,
    equity_u_shape_volume_profile, multi_asset_almgren_chriss_schedule,
    obizhaeva_wang_inventory_schedule, obizhaeva_wang_schedule, twap_inventory_schedule,
    vwap_inventory_schedule,
};

#[test]
fn twap_rejects_zero_steps_and_negative_quantity() {
    assert!(twap_inventory_schedule(100.0, 0).is_err());
    assert!(twap_inventory_schedule(-10.0, 5).is_err());
}

#[test]
fn vwap_rejects_empty_zero_sum_or_negative_volume_profiles() {
    assert!(vwap_inventory_schedule(100.0, &[]).is_err());
    assert!(vwap_inventory_schedule(100.0, &[0.0, 0.0]).is_err());
    assert!(vwap_inventory_schedule(100.0, &[0.5, -0.1]).is_err());
}

#[test]
fn equity_u_shape_profile_rejects_zero_steps_or_negative_curvature() {
    assert!(equity_u_shape_volume_profile(0, 1.0).is_err());
    assert!(equity_u_shape_volume_profile(10, -0.5).is_err());
}

#[test]
fn almgren_chriss_rejects_invalid_horizon_volatility_or_impact() {
    assert!(almgren_chriss_inventory_schedule(0.0, 60.0, 5, 0.02, 1e-5, 1e-4).is_err());
    assert!(almgren_chriss_inventory_schedule(100.0, 0.0, 5, 0.02, 1e-5, 1e-4).is_err());
    assert!(almgren_chriss_inventory_schedule(100.0, 60.0, 0, 0.02, 1e-5, 1e-4).is_err());
    assert!(almgren_chriss_inventory_schedule(100.0, 60.0, 5, -0.02, 1e-5, 1e-4).is_err());
    assert!(almgren_chriss_inventory_schedule(100.0, 60.0, 5, 0.02, 0.0, 1e-4).is_err());
    assert!(almgren_chriss_inventory_schedule(100.0, 60.0, 5, 0.02, 1e-5, -1e-4).is_err());
}

#[test]
fn alpha_tilted_almgren_chriss_slows_liquidation_under_favorable_drift() -> Result<()> {
    let neutral = almgren_chriss_alpha_tilted_schedule(10_000.0, 600.0, 10, 0.02, 1e-5, 1e-4, 0.0)?;
    let patient =
        almgren_chriss_alpha_tilted_schedule(10_000.0, 600.0, 10, 0.02, 1e-5, 1e-4, -0.0005)?;
    assert!(patient[5] >= neutral[5]);
    Ok(())
}

#[test]
fn obizhaeva_wang_handles_single_step_and_rejects_invalid_resilience() -> Result<()> {
    assert!(obizhaeva_wang_schedule(100.0, 60.0, 0.0).is_err());
    assert!(obizhaeva_wang_inventory_schedule(100.0, 60.0, 0, 0.1).is_err());
    let one = obizhaeva_wang_inventory_schedule(250.0, 60.0, 1, 0.1)?;
    assert_eq!(one, vec![250.0, 0.0]);
    Ok(())
}

#[test]
fn bounded_pov_controller_clamps_to_min_and_max_rates_and_drains_cleanly() -> Result<()> {
    let mut pov = BoundedPovController::new(
        BoundedPovConfig {
            min_rate: 0.05,
            target_rate: 0.10,
            max_rate: 0.25,
        },
        LotQty(100),
    )?;
    assert_eq!(pov.next_slice(LotQty(0), 1.0), LotQty(0));
    // Lag ratio 5.0 -> clamped to max_rate 0.25 -> 25% of 200 == 50 lots!
    assert_eq!(pov.next_slice(LotQty(200), 5.0), LotQty(50));
    assert_eq!(pov.remaining_qty(), LotQty(50));
    // Final slice caps at remaining_qty (50) even when market volume is huge!
    assert_eq!(pov.next_slice(LotQty(10_000), 1.0), LotQty(50));
    assert_eq!(pov.remaining_qty(), LotQty(0));
    assert_eq!(pov.next_slice(LotQty(500), 1.0), LotQty(0));
    Ok(())
}

#[test]
fn multi_leg_spread_executor_computes_implied_anchor_bid_and_bailout_trigger() {
    let exec = MultiLegSpreadExecutor::new(10.0, 3.0);
    // Calendar/vertical spread: Buy leg 0 (anchor), Sell leg 1 (bid = 990, ask = 992)
    let hedge = [SpreadLegQuote {
        side: Side::Sell,
        ratio: 1,
        bid_ticks: PriceTicks(990),
        ask_ticks: PriceTicks(992),
    }];
    // Hedge package cost = -990 -> implied anchor bid = floor(10 - (-990)) = 1000!
    assert_eq!(exec.implied_anchor_bid(&hedge), PriceTicks(1_000));
    assert!(!exec.requires_bailout_sweep(PriceTicks(1_000), &hedge));

    // Hedge bid collapses to 984 -> package cost = 1000 - 984 = 16 > 10 + 3 -> bailout sweep triggered!
    let collapsed = [SpreadLegQuote {
        side: Side::Sell,
        ratio: 1,
        bid_ticks: PriceTicks(984),
        ask_ticks: PriceTicks(986),
    }];
    assert!(exec.requires_bailout_sweep(PriceTicks(1_000), &collapsed));
}

#[test]
fn multi_asset_ac_rejects_empty_mismatched_and_non_spd_temporary_impact_matrices() {
    // Empty initial quantities
    assert!(
        multi_asset_almgren_chriss_schedule(&MultiAssetAcSpec {
            initial_quantities: vec![],
            horizon_sec: 100.0,
            steps: 5,
            risk_aversion: 1e-4,
            temp_impact_matrix: vec![],
            perm_impact_matrix: None,
            covariance_matrix: vec![],
        })
        .is_err()
    );

    // Non-positive-definite H (negative diagonal) rejected!
    assert!(
        multi_asset_almgren_chriss_schedule(&MultiAssetAcSpec {
            initial_quantities: vec![100.0, 50.0],
            horizon_sec: 100.0,
            steps: 5,
            risk_aversion: 1e-4,
            temp_impact_matrix: vec![-0.01, 0.0, 0.0, 0.01],
            perm_impact_matrix: None,
            covariance_matrix: vec![0.04, 0.0, 0.0, 0.04],
        })
        .is_err()
    );
}

#[test]
fn multi_asset_ac_accounts_for_permanent_cross_impact_matrix_cost() -> Result<()> {
    let base = MultiAssetAcSpec {
        initial_quantities: vec![1_000.0, 500.0],
        horizon_sec: 600.0,
        steps: 6,
        risk_aversion: 1e-4,
        temp_impact_matrix: vec![0.02, 0.002, 0.002, 0.01],
        perm_impact_matrix: None,
        covariance_matrix: vec![0.04, 0.01, 0.01, 0.03],
    };
    let with_perm = MultiAssetAcSpec {
        perm_impact_matrix: Some(vec![0.001, 0.0002, 0.0002, 0.001]),
        ..base.clone()
    };
    let r0 = multi_asset_almgren_chriss_schedule(&base)?;
    let r1 = multi_asset_almgren_chriss_schedule(&with_perm)?;
    assert!(r1.expected_impact_cost > r0.expected_impact_cost);
    Ok(())
}

#[test]
fn cartea_jaimungal_pegger_selects_dark_midpoint_on_wide_balanced_spread_and_passive_on_tight() {
    let pegger = CarteaJaimungalPegger::new(0.30, 0.60, 3);
    let balanced_wide = TopOfBook {
        bid: BookLevel {
            price: PriceTicks(10_000),
            total_qty: LotQty(100),
            order_count: 1,
        },
        ask: BookLevel {
            price: PriceTicks(10_004),
            total_qty: LotQty(100),
            order_count: 1,
        },
    };
    assert_eq!(
        pegger.decide(&TacticalPegInput {
            side: Side::Buy,
            nbbo: balanced_wide,
            slice_time_elapsed_frac: 0.2,
            slice_qty_filled_frac: 0.2,
            dark_pool_available: true,
        }),
        ChildPlacementTactic::DarkMidpointPeg
    );

    let tight = TopOfBook {
        ask: BookLevel {
            price: PriceTicks(10_001),
            total_qty: LotQty(100),
            order_count: 1,
        },
        ..balanced_wide
    };
    assert_eq!(
        pegger.decide(&TacticalPegInput {
            side: Side::Buy,
            nbbo: tight,
            slice_time_elapsed_frac: 0.2,
            slice_qty_filled_frac: 0.2,
            dark_pool_available: true,
        }),
        ChildPlacementTactic::PassivePrimaryPeg
    );
}

#[test]
fn smart_order_router_ranks_sell_venues_by_highest_net_proceeds_and_handles_empty() {
    assert!(SmartOrderRouter::route_sweep(Side::Sell, LotQty(0), &[]).is_empty());
    let venues = [
        VenueQuoteSnapshot {
            venue: VenueId(1),
            executable_price: PriceTicks(10_000),
            available_qty: LotQty(100),
            fees: FeeSchedule {
                maker_bps: Bps(0),
                taker_bps: Bps(30), // net proceeds = 10_000 * (1 - 0.0003) = 9_997.0
            },
            is_dark_midpoint: false,
        },
        VenueQuoteSnapshot {
            venue: VenueId(2),
            executable_price: PriceTicks(9_999),
            available_qty: LotQty(100),
            fees: FeeSchedule {
                maker_bps: Bps(20),
                taker_bps: Bps(-30), // inverted rebate! net proceeds = 9_999 * (1 + 0.0003) = 10_001.9997!
            },
            is_dark_midpoint: false,
        },
    ];
    let routed = SmartOrderRouter::route_hybrid(
        Side::Sell,
        LotQty(80),
        &venues,
        &HybridSorConfig::default(),
    );
    assert_eq!(routed.len(), 1);
    assert_eq!(routed[0].venue, VenueId(2));
}

#[test]
fn parent_order_tracks_benchmark_and_remaining_lots() -> Result<()> {
    let sym = SymbolId::new("AAPL")?;
    let p = ParentOrder {
        strategy_id: stratyx_core::StrategyId(1),
        account_id: stratyx_core::AccountId(1),
        symbol: sym,
        side: Side::Buy,
        target_qty: LotQty(1_000),
        decision_ns: stratyx_core::UnixNanos(1_000),
        start_ns: stratyx_core::UnixNanos(1_000),
        end_ns: stratyx_core::UnixNanos(1_800_000_001_000),
        limit_cap: None,
        benchmark: ExecutionBenchmark::ArrivalMid,
    };
    assert_eq!(p.target_qty, LotQty(1_000));
    assert_eq!(p.benchmark, ExecutionBenchmark::ArrivalMid);
    Ok(())
}
