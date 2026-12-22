//! Granular single-responsibility boundary, statistical-edge, and tail-risk invariant tests for
//! `stratyx-analytics` (`U8`).

use stratyx_analytics::{
    ImplementationShortfallBreakdown, ImplementationShortfallInput, PortfolioRiskMetrics,
    StreamingMarkoutWheel, ab_routing_min_sample_size, alpha_decay_half_life,
    cppi_drawdown_brake_multiplier, cscv_probability_of_backtest_overfitting,
    deflated_sharpe_ratio, estimate_pre_trade_impact, estimate_sqrt_capacity_notional,
    fractional_kelly_leverage, pearson_ic, probabilistic_sharpe_ratio,
    purged_embargoed_kfold_splits, rolling_sharpe_series, spearman_rank_ic,
    underwater_drawdown_from_equity, volatility_target_scale,
};
use stratyx_core::{Result, Side, UnixNanos};

#[test]
fn pre_trade_impact_rejects_non_positive_notional_adv_or_volatility() {
    assert!(estimate_pre_trade_impact(0.0, 1e6, 0.02, 0.5, 1.0, 0.1).is_err());
    assert!(estimate_pre_trade_impact(1e4, 0.0, 0.02, 0.5, 1.0, 0.1).is_err());
    assert!(estimate_pre_trade_impact(1e4, 1e6, 0.0, 0.5, 1.0, 0.1).is_err());
    assert!(estimate_pre_trade_impact(1e4, 1e6, 0.02, -0.1, 1.0, 0.1).is_err());
}

#[test]
fn perold_is_rejects_overfill_negative_executed_or_non_positive_benchmarks() {
    let base = ImplementationShortfallInput {
        side: Side::Buy,
        target_qty: 100.0,
        executed_qty: 120.0,
        decision_price: 100.0,
        arrival_price: 100.0,
        avg_fill_price: 100.0,
        horizon_close_price: 100.0,
        explicit_fees_cash: 0.0,
    };
    assert!(ImplementationShortfallBreakdown::compute(&base).is_err());
    assert!(
        ImplementationShortfallBreakdown::compute(&ImplementationShortfallInput {
            executed_qty: -1.0,
            ..base
        })
        .is_err()
    );
    assert!(
        ImplementationShortfallBreakdown::compute(&ImplementationShortfallInput {
            executed_qty: 50.0,
            decision_price: 0.0,
            ..base
        })
        .is_err()
    );
}

#[test]
fn perold_is_zero_execution_attributes_100_percent_to_opportunity_cost_and_fees() -> Result<()> {
    let res = ImplementationShortfallBreakdown::compute(&ImplementationShortfallInput {
        side: Side::Buy,
        target_qty: 1_000.0,
        executed_qty: 0.0,
        decision_price: 100.0,
        arrival_price: 100.5,
        avg_fill_price: 0.0,
        horizon_close_price: 102.0,
        explicit_fees_cash: 5.0,
    })?;
    assert_eq!(res.delay_cost_cash, 0.0);
    assert_eq!(res.execution_impact_cash, 0.0);
    assert!((res.opportunity_cost_cash - 2_000.0).abs() < 1e-9);
    assert!((res.total_shortfall_cash - 2_005.0).abs() < 1e-9);
    Ok(())
}

#[test]
fn perold_is_sell_mandate_measures_price_drop_below_decision_as_positive_cost() -> Result<()> {
    let res = ImplementationShortfallBreakdown::compute(&ImplementationShortfallInput {
        side: Side::Sell,
        target_qty: 500.0,
        executed_qty: 500.0,
        decision_price: 100.0,
        arrival_price: 99.80,
        avg_fill_price: 99.50,
        horizon_close_price: 99.00,
        explicit_fees_cash: 10.0,
    })?;
    assert!((res.delay_cost_cash - 100.0).abs() < 1e-9);
    assert!((res.execution_impact_cash - 150.0).abs() < 1e-9);
    assert!((res.total_shortfall_cash - 260.0).abs() < 1e-9);
    Ok(())
}

#[test]
fn streaming_markout_wheel_rejects_empty_or_zero_horizons() {
    assert!(StreamingMarkoutWheel::new(vec![]).is_err());
    assert!(StreamingMarkoutWheel::new(vec![0]).is_err());
}

#[test]
fn streaming_markout_wheel_sell_fill_shows_positive_capture_when_mid_drops() -> Result<()> {
    let mut w = StreamingMarkoutWheel::new(vec![1_000])?;
    w.record_fill(UnixNanos(100), Side::Sell, 50.0, 100.00, 100.00, 0.0);
    w.on_mid_tick(UnixNanos(1_200), 99.80); // sold at 100, price fell to 99.80 -> +20 bps favorable markout!
    assert!(w.summary().curve[0].mean_markout_bps > 15.0);
    Ok(())
}

#[test]
fn ab_routing_power_returns_zero_on_non_positive_inputs() {
    assert_eq!(ab_routing_min_sample_size(0.0, 1.0, 1.96, 0.84), 0);
    assert_eq!(ab_routing_min_sample_size(5.0, 0.0, 1.96, 0.84), 0);
    assert_eq!(ab_routing_min_sample_size(5.0, 1.0, 0.0, 0.84), 0);
    assert_eq!(ab_routing_min_sample_size(5.0, 1.0, 1.96, 0.0), 0);
}

#[test]
fn pearson_and_spearman_ic_handle_constant_vectors_ties_and_mismatched_lengths() -> Result<()> {
    assert!(pearson_ic(&[1.0], &[1.0]).is_err());
    assert!(pearson_ic(&[1.0, 2.0], &[1.0]).is_err());
    assert_eq!(pearson_ic(&[5.0, 5.0, 5.0], &[1.0, 2.0, 3.0])?, 0.0);
    // Tied ranks handled via average rank without NaN
    let r = spearman_rank_ic(&[1.0, 1.0, 2.0, 3.0], &[0.1, 0.2, 0.3, 0.4])?;
    assert!(r > 0.8 && r <= 1.0);
    Ok(())
}

#[test]
fn alpha_decay_half_life_returns_none_when_ic_does_not_decay() {
    assert_eq!(alpha_decay_half_life(&[1.0], &[0.05]), None);
    assert_eq!(
        alpha_decay_half_life(&[1.0, 2.0, 3.0], &[0.03, 0.04, 0.05]),
        None
    );
}

#[test]
fn purged_kfold_rejects_fewer_than_two_folds_or_insufficient_samples() {
    assert!(purged_embargoed_kfold_splits(20, 1, 1, 1).is_err());
    assert!(purged_embargoed_kfold_splits(5, 4, 1, 1).is_err());
}

#[test]
fn psr_and_dsr_validate_sample_length_and_trial_parameters() -> Result<()> {
    assert!(probabilistic_sharpe_ratio(0.2, 0.0, 2, 0.0, 3.0).is_err());
    assert!(deflated_sharpe_ratio(0.2, 100, 0.0, 3.0, 0, 0.1).is_err());
    assert!(deflated_sharpe_ratio(0.2, 100, 0.0, 3.0, 10, -0.1).is_err());

    // For n_trials == 1, DSR equals PSR against benchmark 0.0 identically!
    let p = probabilistic_sharpe_ratio(0.15, 0.0, 100, 0.0, 3.0)?;
    let d = deflated_sharpe_ratio(0.15, 100, 0.0, 3.0, 1, 0.1)?;
    assert!((p - d).abs() < 1e-12);
    Ok(())
}

#[test]
fn cscv_pbo_rejects_odd_slices_single_trial_and_short_matrices() {
    assert!(cscv_probability_of_backtest_overfitting(40, 1, &[0.0; 40], 4).is_err());
    assert!(cscv_probability_of_backtest_overfitting(40, 3, &[0.0; 120], 5).is_err());
    assert!(cscv_probability_of_backtest_overfitting(40, 3, &[0.0; 120], 2).is_err());
    assert!(cscv_probability_of_backtest_overfitting(6, 3, &[0.0; 18], 4).is_err());
}

#[test]
fn capacity_kelly_vol_target_and_cppi_handle_boundary_regimes() {
    assert_eq!(
        estimate_sqrt_capacity_notional(0.0, 0.02, 0.5, 25.0, 0.5),
        0.0
    );
    // Zero vol yields 0.0 Kelly leverage, while extreme negative return clamps to -max_leverage
    assert_eq!(fractional_kelly_leverage(0.10, 0.0, 0.5, 2.0), 0.0);
    assert_eq!(fractional_kelly_leverage(-0.50, 0.20, 0.5, 2.0), -2.0);
    // Tiny realized vol clamps to max_scale ceiling!
    assert_eq!(volatility_target_scale(0.15, 0.001, 3.0), 3.0);
    // Zero drawdown yields full 1.0x CPPI multiplier
    assert_eq!(cppi_drawdown_brake_multiplier(0.0, 0.20, 4.0), 1.0);
}

#[test]
fn portfolio_risk_metrics_rejects_short_or_nan_returns_and_penalizes_negative_skew_in_cf_var()
-> Result<()> {
    assert!(PortfolioRiskMetrics::from_returns(&[0.01], 252.0, 0.0).is_err());
    assert!(PortfolioRiskMetrics::from_returns(&[0.01, f64::NAN, 0.02], 252.0, 0.0).is_err());

    // Negatively skewed crash-prone series -> Cornish-Fisher 99% VaR > 0
    let crashy = [
        0.005, 0.006, 0.004, 0.005, 0.007, 0.004, 0.005, 0.006, 0.005, -0.085, 0.004, 0.005,
    ];
    let m = PortfolioRiskMetrics::from_returns(&crashy, 252.0, 0.0)?;
    assert!(m.skewness < -1.0);
    assert!(m.cornish_fisher_var_99 > 0.02);
    Ok(())
}

#[test]
fn underwater_drawdown_handles_empty_and_rolling_sharpe_rejects_oversized_window() {
    assert!(underwater_drawdown_from_equity(&[]).is_empty());
    assert!(rolling_sharpe_series(&[0.01, 0.02, 0.03], 5, 252.0).is_empty());
    assert!(rolling_sharpe_series(&[0.01, 0.02, 0.03], 1, 252.0).is_empty());
}
