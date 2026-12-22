//! Property-based Perold Implementation Shortfall telescoping & tail-risk (`CVaR >= VaR`)
//! conservation suites (`proptest`), plus alpha decay, Purged K-Fold CV, `PSR`/`DSR`, and
//! `CSCV/PBO` overfitting tests for `stratyx-analytics` (`U8`).

use proptest::prelude::*;
use stratyx_analytics::{
    ImplementationShortfallBreakdown, ImplementationShortfallInput, PortfolioRiskMetrics,
    StreamingMarkoutWheel, ab_routing_min_sample_size, alpha_decay_half_life,
    compute_venue_scorecards, cppi_drawdown_brake_multiplier,
    cscv_probability_of_backtest_overfitting, deflated_sharpe_ratio, estimate_pre_trade_impact,
    estimate_sqrt_capacity_notional, fractional_kelly_leverage, pearson_ic,
    probabilistic_sharpe_ratio, purged_embargoed_kfold_splits, rolling_sharpe_series,
    spearman_rank_ic, underwater_drawdown_from_equity, volatility_target_scale,
};
use stratyx_core::{Result, Side, SymbolId, UnixNanos};
use stratyx_data::FillRecordRow;

#[test]
fn pre_trade_impact_and_markout_wheel_attribute_venue_adverse_selection() -> Result<()> {
    let imp = estimate_pre_trade_impact(1_000_000.0, 25_000_000.0, 0.02, 0.5, 2.5, 0.25)?;
    assert!(imp.expected_impact_bps > 0.0 && imp.timing_risk_std_bps > 0.0);

    let mut wheel = StreamingMarkoutWheel::new(vec![1_000_000, 10_000_000])?;
    // Buy at 100.02 when mid is 100.00; mid drops to 99.95 at +1ms and 99.90 at +10ms (toxic fill!)
    wheel.record_fill(UnixNanos(1_000), Side::Buy, 100.0, 100.02, 100.00, 0.0);
    wheel.on_mid_tick(UnixNanos(1_001_500), 99.95);
    wheel.on_mid_tick(UnixNanos(10_002_000), 99.90);
    let prof = wheel.summary();
    assert_eq!(prof.curve.len(), 2);
    assert!(prof.curve[0].mean_markout_bps < 0.0);

    let sym = SymbolId::new("AAPL")?;
    let fills = [
        FillRecordRow {
            fill_ns: UnixNanos(1_000),
            venue: String::from("IEX"),
            symbol: sym,
            side: Side::Buy,
            qty: 500.0,
            fill_price: 100.00,
            mid_at_fill: 100.01,
            mid_plus_1s: 100.03,
            fee_cash: 0.50,
        },
        FillRecordRow {
            fill_ns: UnixNanos(2_000),
            venue: String::from("TOXIC_LIT"),
            symbol: sym,
            side: Side::Buy,
            qty: 500.0,
            fill_price: 100.03,
            mid_at_fill: 100.01,
            mid_plus_1s: 99.96,
            fee_cash: 1.50,
        },
    ];
    let cards = compute_venue_scorecards(&fills);
    assert_eq!(cards.len(), 2);

    let n_small = ab_routing_min_sample_size(8.0, 1.0, 1.96, 0.8416);
    let n_large = ab_routing_min_sample_size(8.0, 2.0, 1.96, 0.8416);
    assert!(n_small > n_large && n_large > 10);
    Ok(())
}

#[test]
fn ic_alpha_decay_purged_kfold_and_psr_dsr_pbo_guards_detect_leakage_and_overfitting() -> Result<()>
{
    let sig = [1.0, 2.0, 3.0, 4.0, 5.0];
    let ret = [0.01, 0.02, 0.03, 0.04, 0.05];
    assert!((pearson_ic(&sig, &ret)? - 1.0).abs() < 1e-12);
    assert!((spearman_rank_ic(&sig, &[0.01, 0.02, 0.03, 0.04, 50.0])? - 1.0).abs() < 1e-12);

    let hl = alpha_decay_half_life(&[1.0, 2.0, 3.0], &[0.08, 0.04, 0.02])
        .ok_or_else(|| stratyx_core::Error::invalid("hl", "expected finite half-life"))?;
    assert!((hl - 1.0).abs() < 1e-6);

    // Purged & Embargoed K-Fold: verify zero index in train_indices leaks within label_horizon before test
    // or embargo_bars after test!
    let splits = purged_embargoed_kfold_splits(60, 3, 4, 3)?;
    assert_eq!(splits.len(), 3);
    for sp in &splits {
        let t_min = *sp.test_indices.first().unwrap_or(&0);
        let t_max = *sp.test_indices.last().unwrap_or(&0);
        for &tr in &sp.train_indices {
            assert!(tr + 4 < t_min || tr > t_max + 3);
        }
    }

    // DSR decreases strictly as number of trials increases from 1 to 100!
    let psr = probabilistic_sharpe_ratio(0.18, 0.0, 252, -0.2, 3.5)?;
    let dsr_10 = deflated_sharpe_ratio(0.18, 252, -0.2, 3.5, 10, 0.08)?;
    let dsr_200 = deflated_sharpe_ratio(0.18, 252, -0.2, 3.5, 200, 0.08)?;
    assert!(psr > dsr_10 && dsr_10 > dsr_200);

    // CSCV / PBO on dominant genuine signal vs symmetric noise
    let n_periods = 48_usize;
    let n_trials = 4_usize;
    let mut trial_rets = vec![0.0_f64; n_periods * n_trials];
    for t in 0..n_periods {
        trial_rets[t * n_trials] = 0.015 + ((t % 3) as f64) * 0.002; // strong consistent alpha
        trial_rets[t * n_trials + 1] = if t % 2 == 0 { 0.003 } else { -0.004 };
        trial_rets[t * n_trials + 2] = if t % 3 == 0 { 0.002 } else { -0.003 };
        trial_rets[t * n_trials + 3] = -0.005;
    }
    let cscv = cscv_probability_of_backtest_overfitting(n_periods, n_trials, &trial_rets, 6)?;
    assert_eq!(cscv.combinations_evaluated, 20); // C(6, 3) == 20!
    assert!(cscv.pbo < 0.25);

    // Capacity & dynamic sizing
    assert!(estimate_sqrt_capacity_notional(50_000_000.0, 0.02, 0.5, 50.0, 0.5) > 100_000.0);
    assert!(fractional_kelly_leverage(0.10, 0.20, 0.5, 3.0) > 0.0);
    assert!((volatility_target_scale(0.15, 0.30, 2.0) - 0.5).abs() < 1e-9);
    assert_eq!(cppi_drawdown_brake_multiplier(0.25, 0.20, 4.0), 0.0);
    Ok(())
}

#[test]
fn underwater_drawdown_and_rolling_sharpe_series_track_peaks_and_windows() {
    let dd = underwater_drawdown_from_equity(&[100.0, 110.0, 99.0, 115.0]);
    assert_eq!(dd.len(), 4);
    assert!((dd[2] + 10.0).abs() < 1e-9); // 99 vs 110 peak == -10.0% underwater!
    assert!(dd[3].abs() < 1e-12);

    let rets = [0.01, 0.015, -0.005, 0.012, 0.008, 0.011, -0.002, 0.009];
    let roll = rolling_sharpe_series(&rets, 4, 252.0);
    assert_eq!(roll.len(), 5);
}

proptest! {
    #[test]
    fn perold_four_part_implementation_shortfall_telescopes_identically_for_buys_and_sells(
        is_buy in any::<bool>(),
        target_qty in 10.0_f64..100_000.0_f64,
        fill_frac in 0.0_f64..=1.0_f64,
        decision_px in 10.0_f64..1_000.0_f64,
        arrival_px in 10.0_f64..1_000.0_f64,
        avg_fill_px in 10.0_f64..1_000.0_f64,
        close_px in 10.0_f64..1_000.0_f64,
        fees in -500.0_f64..2_000.0_f64,
    ) {
        let side = if is_buy { Side::Buy } else { Side::Sell };
        let exec_qty = target_qty * fill_frac;
        let Ok(is_out) = ImplementationShortfallBreakdown::compute(&ImplementationShortfallInput {
            side,
            target_qty,
            executed_qty: exec_qty,
            decision_price: decision_px,
            arrival_price: arrival_px,
            avg_fill_price: avg_fill_px,
            horizon_close_price: close_px,
            explicit_fees_cash: fees,
        }) else {
            return Ok(());
        };

        let sum_parts = is_out.delay_cost_cash
            + is_out.execution_impact_cash
            + is_out.opportunity_cost_cash
            + is_out.explicit_fees_cash;
        prop_assert!((sum_parts - is_out.total_shortfall_cash).abs() < 1e-7);

        // Paper portfolio PnL minus actual portfolio PnL == total_shortfall_cash!
        let s = side.sign() as f64;
        let paper_gain = s * target_qty * (close_px - decision_px);
        let actual_gain = s * exec_qty * (close_px - avg_fill_px) - fees;
        let direct_shortfall = paper_gain - actual_gain;
        prop_assert!((direct_shortfall - is_out.total_shortfall_cash).abs() < 1e-6);
    }

    #[test]
    fn portfolio_risk_metrics_satisfy_coherent_cvar_dominance_and_bounded_drawdowns(
        raw_rets in prop::collection::vec(-250_i32..280_i32, 12..120)
    ) {
        let rets: Vec<f64> = raw_rets.into_iter().map(|bps| f64::from(bps) * 0.0005).collect();
        if let Ok(m) = PortfolioRiskMetrics::from_returns(&rets, 252.0, 0.0) {
            prop_assert!(m.historical_cvar_95 + 1e-12 >= m.historical_var_95);
            prop_assert!(m.historical_cvar_99 + 1e-12 >= m.historical_var_99);
            prop_assert!(m.historical_var_99 + 1e-12 >= m.historical_var_95);
            prop_assert!(m.max_drawdown_pct >= 0.0 && m.max_drawdown_pct <= 100.0);
            prop_assert!(m.win_rate >= 0.0 && m.win_rate <= 1.0);
            for &u in &m.underwater_drawdown_pct {
                prop_assert!(u <= 1e-12);
            }
        }
    }
}
