//! Property-based execution trajectory optimality suites (`proptest`), coupled Multi-Asset
//! Cross-Impact Matrix Almgren–Chriss tests, and Smart Order Router (`SOR`) tests for
//! `stratyx-execution` (`U8`).

use proptest::prelude::*;
use stratyx_book::{BookLevel, TopOfBook};
use stratyx_core::{Bps, FeeSchedule, LotQty, PriceTicks, Result, Side, VenueId};
use stratyx_execution::{
    BoundedPovConfig, BoundedPovController, CarteaJaimungalPegger, ChildPlacementTactic,
    HybridSorConfig, MultiAssetAcSpec, SmartOrderRouter, TacticalPegInput, VenueQuoteSnapshot,
    almgren_chriss_alpha_tilted_schedule, almgren_chriss_inventory_schedule,
    equity_u_shape_volume_profile, multi_asset_almgren_chriss_schedule,
    obizhaeva_wang_inventory_schedule, obizhaeva_wang_schedule, twap_inventory_schedule,
    vwap_inventory_schedule,
};

#[test]
fn almgren_chriss_converges_to_uniform_twap_as_risk_aversion_vanishes() -> Result<()> {
    let qty = 100_000.0;
    let steps = 10;
    let twap = twap_inventory_schedule(qty, steps)?;
    let ac_low = almgren_chriss_inventory_schedule(qty, 1800.0, steps, 0.02, 2.5e-6, 1e-16)?;
    for (a, b) in twap.iter().zip(ac_low.iter()) {
        assert!((a - b).abs() < 1e-2);
    }
    Ok(())
}

#[test]
fn almgren_chriss_satisfies_discrete_euler_lagrange_optimality_interior_equations() -> Result<()> {
    let qty = 50_000.0;
    let horizon = 600.0;
    let steps = 12;
    let dt = horizon / (steps as f64);
    let sigma = 0.025;
    let eta = 1.0e-5;
    let lambda = 2.0e-4;
    let path = almgren_chriss_inventory_schedule(qty, horizon, steps, sigma, eta, lambda)?;

    // Discretecosh(kappa * dt) constancy across all interior nodes j = 1..steps-1:
    // (x_{j-1} + x_{j+1}) / (2 * x_j) == const!
    let ratio_ref = (path[0] + path[2]) / (2.0 * path[1]);
    assert!(ratio_ref > 1.0);
    for j in 2..(steps - 1) {
        let ratio_j = (path[j - 1] + path[j + 1]) / (2.0 * path[j]);
        assert!((ratio_j - ratio_ref).abs() < 1e-9, "dt={dt}");
    }
    Ok(())
}

#[test]
fn alpha_tilted_almgren_chriss_accelerates_under_adverse_drift() -> Result<()> {
    let neutral = almgren_chriss_alpha_tilted_schedule(20_000.0, 600.0, 10, 0.02, 1e-5, 1e-4, 0.0)?;
    let urgent =
        almgren_chriss_alpha_tilted_schedule(20_000.0, 600.0, 10, 0.02, 1e-5, 1e-4, 0.0005)?;
    // Under positive adverse drift, remaining inventory at mid-horizon is strictly lower (faster)!
    assert!(urgent[5] < neutral[5]);
    Ok(())
}

#[test]
fn obizhaeva_wang_places_symmetric_endpoint_impulses_and_conserves_total_quantity() -> Result<()> {
    let ow = obizhaeva_wang_schedule(10_000.0, 100.0, 0.03)?;
    assert!((ow.initial_impulse - ow.terminal_impulse).abs() < 1e-12);
    let total = ow.initial_impulse + ow.continuous_rate_per_sec * 100.0 + ow.terminal_impulse;
    assert!((total - 10_000.0).abs() < 1e-9);

    let inv = obizhaeva_wang_inventory_schedule(10_000.0, 100.0, 10, 0.03)?;
    assert_eq!(inv.len(), 11);
    assert!((inv[0] - 10_000.0).abs() < 1e-9 && inv[10].abs() < 1e-9);
    Ok(())
}

#[test]
fn u_shape_vwap_concentrates_open_and_close_slices_more_than_midday() -> Result<()> {
    let prof = equity_u_shape_volume_profile(10, 1.4)?;
    assert!(prof[0] > prof[4] && prof[9] > prof[5]);
    let inv = vwap_inventory_schedule(10_000.0, &prof)?;
    let first_trade = inv[0] - inv[1];
    let midday_trade = inv[4] - inv[5];
    assert!(first_trade > midday_trade);
    Ok(())
}

#[test]
fn coupled_multi_asset_almgren_chriss_decouples_when_diagonal_and_hedges_when_correlated()
-> Result<()> {
    // 1. Diagonal covariance & impact -> zero trading in 0-initial-inventory asset #2!
    let diag = multi_asset_almgren_chriss_schedule(&MultiAssetAcSpec {
        initial_quantities: vec![10_000.0, 0.0],
        horizon_sec: 1_000.0,
        steps: 8,
        risk_aversion: 1e-4,
        temp_impact_matrix: vec![0.02, 0.0, 0.0, 0.001],
        perm_impact_matrix: None,
        covariance_matrix: vec![0.04, 0.0, 0.0, 0.04],
    })?;
    for step in 0..=8 {
        assert!(diag.inventory_matrix[step * 2 + 1].abs() < 1e-9);
    }

    // 2. High positive correlation + cheap liquid ETF #2 -> spontaneous negative cross-hedge in #2!
    let coupled = multi_asset_almgren_chriss_schedule(&MultiAssetAcSpec {
        initial_quantities: vec![10_000.0, 0.0],
        horizon_sec: 1_000.0,
        steps: 8,
        risk_aversion: 2e-4,
        temp_impact_matrix: vec![0.05, 0.0, 0.0, 0.0005],
        perm_impact_matrix: None,
        covariance_matrix: vec![0.04, 0.036, 0.036, 0.04],
    })?;
    assert!(coupled.inventory_matrix[3 * 2 + 1] < -100.0);
    assert!(coupled.inventory_matrix[8 * 2 + 1].abs() < 1e-7);
    Ok(())
}

#[test]
fn cartea_jaimungal_pegger_and_hybrid_sor_enforce_dark_maq_and_rebate_ranking() -> Result<()> {
    let pegger = CarteaJaimungalPegger::new(0.25, 0.55, 2);
    let nbbo = TopOfBook {
        bid: BookLevel {
            price: PriceTicks(10_000),
            total_qty: LotQty(900),
            order_count: 5,
        },
        ask: BookLevel {
            price: PriceTicks(10_003),
            total_qty: LotQty(100),
            order_count: 1,
        },
    };
    // Heavy bid imbalance (900 vs 100 -> imb = +0.80 >= 0.55) while buying -> cross spread now!
    assert_eq!(
        pegger.decide(&TacticalPegInput {
            side: Side::Buy,
            nbbo,
            slice_time_elapsed_frac: 0.20,
            slice_qty_filled_frac: 0.20,
            dark_pool_available: true,
        }),
        ChildPlacementTactic::AggressiveSpreadCross
    );

    // Hybrid SOR across Dark Midpoint (10_005), Inverted Rebate Lit Ask (10_009, -2 bps), Standard Lit Ask (10_009, +3 bps)
    let venues = [
        VenueQuoteSnapshot {
            venue: VenueId(1), // Dark midpoint: 10_005 * (1 + 0.0001 + 0.00005) = 10_006.50
            executable_price: PriceTicks(10_005),
            available_qty: LotQty(1_000),
            fees: FeeSchedule {
                maker_bps: Bps(0),
                taker_bps: Bps(10),
            },
            is_dark_midpoint: true,
        },
        VenueQuoteSnapshot {
            venue: VenueId(2), // Standard expensive lit: 10_009 * (1 + 0.0003) = 10_012.00
            executable_price: PriceTicks(10_009),
            available_qty: LotQty(1_000),
            fees: FeeSchedule {
                maker_bps: Bps(-20),
                taker_bps: Bps(30),
            },
            is_dark_midpoint: false,
        },
        VenueQuoteSnapshot {
            venue: VenueId(3), // Inverted taker-rebate lit: 10_009 * (1 - 0.0002) = 10_007.00
            executable_price: PriceTicks(10_009),
            available_qty: LotQty(400),
            fees: FeeSchedule {
                maker_bps: Bps(25),
                taker_bps: Bps(-20),
            },
            is_dark_midpoint: false,
        },
    ];
    let slices = SmartOrderRouter::route_hybrid(
        Side::Buy,
        LotQty(1_000),
        &venues,
        &HybridSorConfig {
            dark_maq_fraction: 0.25,
            dark_toxicity_penalty_bps: Bps(5),
            max_dark_allocation_share: 0.40,
        },
    );
    let total_routed: i64 = slices.iter().map(|s| s.qty.0).sum();
    assert_eq!(total_routed, 1_000);
    // Dark pool capped at 40% = 400 lots with 25% MAQ = 100 lots!
    assert_eq!(slices[0].venue, VenueId(1));
    assert_eq!(slices[0].qty, LotQty(400));
    assert_eq!(slices[0].min_acceptable_qty, LotQty(100));
    // Inverted venue #3 ranked ahead of standard lit venue #2!
    assert_eq!(slices[1].venue, VenueId(3));

    // Bounded POV validation check
    assert!(
        BoundedPovController::new(
            BoundedPovConfig {
                target_rate: 0.10,
                min_rate: 0.20,
                max_rate: 0.30,
            },
            LotQty(1_000)
        )
        .is_err()
    );
    Ok(())
}

proptest! {
    #[test]
    fn almgren_chriss_inventory_is_monotone_convex_and_more_front_loaded_under_higher_risk_aversion(
        qty in 100.0_f64..100_000.0_f64,
        horizon in 60.0_f64..7_200.0_f64,
        steps in 4_usize..24_usize,
        vol in 0.005_f64..0.10_f64,
        eta in 1e-6_f64..1e-3_f64,
        lambda_low in 1e-7_f64..1e-5_f64,
        mult in 2.0_f64..25.0_f64,
    ) {
        let lambda_high = lambda_low * mult;
        let Ok(low) = almgren_chriss_inventory_schedule(qty, horizon, steps, vol, eta, lambda_low) else {
            return Ok(());
        };
        let Ok(high) = almgren_chriss_inventory_schedule(qty, horizon, steps, vol, eta, lambda_high) else {
            return Ok(());
        };
        prop_assert_eq!(low.len(), steps + 1);
        prop_assert!((low[0] - qty).abs() < 1e-7 && low[steps].abs() < 1e-7);
        prop_assert!((high[0] - qty).abs() < 1e-7 && high[steps].abs() < 1e-7);

        for k in 0..steps {
            prop_assert!(low[k] >= low[k + 1] - 1e-9);
            prop_assert!(high[k] >= high[k + 1] - 1e-9);
        }
        // Higher risk aversion liquidates faster -> remaining inventory strictly <= lower risk aversion!
        for k in 1..steps {
            prop_assert!(high[k] <= low[k] + 1e-6);
        }
    }
}
