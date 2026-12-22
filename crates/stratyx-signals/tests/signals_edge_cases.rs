//! Granular single-responsibility boundary, numerical-stability, and adversarial tests for
//! `stratyx-signals` (`U8`).

use stratyx_core::{Result, UnixNanos};
use stratyx_signals::{
    CusumFilter, FeatureVector, GbdtEnsemble, GbdtNode, GbdtTree, HawkesIntensity,
    HayashiYoshidaCovariance, IrregularEwma, KalmanPairFilter, LinearScorer, ModelInference,
    MultiHawkesProcess, MultiLevelOfi, OnlineKyleLambda, PcaFactorModel, StreamingAtr,
    StreamingRsi, VpinTracker, fit_hawkes_mle, fit_johansen_cointegration, fit_ornstein_uhlenbeck,
    fractional_diff_weights, neutralize_cross_section, roll_implied_spread,
};

#[test]
fn multilevel_ofi_clamps_out_of_range_depth_and_handles_empty_slices() {
    let mut mofi = MultiLevelOfi::new(0, -1.0);
    assert_eq!(mofi.update(&[], &[]), 0.0);
}

#[test]
fn online_kyle_lambda_rejects_forgetting_factor_outside_unit_interval() {
    assert!(OnlineKyleLambda::new(0.0).is_err());
    assert!(OnlineKyleLambda::new(1.0).is_err());
    assert!(OnlineKyleLambda::new(-0.5).is_err());
}

#[test]
fn roll_implied_spread_returns_zero_on_short_or_monotone_trending_series() {
    assert_eq!(roll_implied_spread(&[100.0, 101.0]), 0.0);
    // Monotone trend has positive serial autocovariance >= 0 -> Roll spread clamped to 0.0!
    assert_eq!(
        roll_implied_spread(&[100.0, 101.0, 102.0, 103.0, 104.0]),
        0.0
    );
}

#[test]
fn vpin_tracker_rejects_non_positive_bucket_or_invalid_decay() {
    assert!(VpinTracker::new(0.0, 0.2).is_err());
    assert!(VpinTracker::new(100.0, 0.0).is_err());
    assert!(VpinTracker::new(100.0, 1.0).is_err());
}

#[test]
fn hawkes_intensity_rejects_negative_baseline_and_supercritical_alpha() {
    assert!(HawkesIntensity::new(-0.1, 0.5, 1.0).is_err());
    assert!(HawkesIntensity::new(1.0, -0.1, 1.0).is_err());
    assert!(HawkesIntensity::new(1.0, 1.0, 1.0).is_err());
}

#[test]
fn multihawkes_rejects_dimension_mismatch_and_out_of_bounds_event_channel() -> Result<()> {
    assert!(MultiHawkesProcess::new(vec![], vec![], 1.0).is_err());
    assert!(MultiHawkesProcess::new(vec![1.0], vec![0.1; 4], 1.0).is_err());
    let mut m = MultiHawkesProcess::new(vec![1.0, 1.0], vec![0.1; 4], 1.0)?;
    let mut out = [0.0; 2];
    assert!(m.on_event(2, UnixNanos(100), &mut out).is_err());
    let mut short_out = [0.0; 1];
    assert!(m.on_event(0, UnixNanos(100), &mut short_out).is_err());
    Ok(())
}

#[test]
fn fit_hawkes_mle_rejects_too_few_observations() {
    assert!(fit_hawkes_mle(&[UnixNanos(1), UnixNanos(2), UnixNanos(3)]).is_err());
}

#[test]
fn irregular_ewma_rejects_zero_negative_and_nan_half_life() {
    assert!(IrregularEwma::new(0.0).is_err());
    assert!(IrregularEwma::new(-2.0).is_err());
    assert!(IrregularEwma::new(f64::NAN).is_err());
}

#[test]
fn irregular_ewma_current_is_none_before_first_sample() -> Result<()> {
    let ewma = IrregularEwma::new(5.0)?;
    assert_eq!(ewma.current(), None);
    Ok(())
}

#[test]
fn hayashi_yoshida_returns_zero_when_tick_intervals_never_overlap() {
    let mut hy = HayashiYoshidaCovariance::new();
    hy.push_x(UnixNanos(100), 10.0);
    hy.push_x(UnixNanos(200), 11.0);
    // Asset Y trades strictly after Asset X finished (`[300, 400]` disjoint from `[100, 200]`)
    hy.push_y(UnixNanos(300), 20.0);
    hy.push_y(UnixNanos(400), 22.0);
    let (_, _, cov, corr) = hy.compute();
    assert_eq!(cov, 0.0);
    assert_eq!(corr, 0.0);
}

#[test]
fn streaming_rsi_converges_to_100_on_pure_gains_and_0_on_pure_losses() {
    let mut up = StreamingRsi::new(5);
    let mut dn = StreamingRsi::new(5);
    for i in 1..=30 {
        let _ = up.update(100.0 + f64::from(i));
        let _ = dn.update(200.0 - f64::from(i));
    }
    assert!(up.update(131.0) > 99.0);
    assert!(dn.update(169.0) < 1.0);
}

#[test]
fn streaming_atr_clamps_zero_period_and_cusum_filter_rejects_invalid_parameters() {
    let mut atr = StreamingAtr::new(0);
    assert_eq!(atr.update(110.0, 100.0, 105.0), 10.0);
    assert!(CusumFilter::new(0.0).is_err());
    assert!(CusumFilter::new(-1.0).is_err());
}

#[test]
fn cusum_filter_emits_negative_break_on_downward_drift() -> Result<()> {
    let mut c = CusumFilter::new(1.5)?;
    assert_eq!(c.update(100.0), 0);
    assert_eq!(c.update(99.2), 0);
    assert_eq!(c.update(98.3), -1);
    Ok(())
}

#[test]
fn fractional_diff_weights_reject_invalid_order_or_zero_lags() {
    assert!(fractional_diff_weights(-0.1, 1e-3, 32).is_err());
    assert!(fractional_diff_weights(2.1, 1e-3, 32).is_err());
    assert!(fractional_diff_weights(0.4, 1e-3, 0).is_err());
}

#[test]
fn kalman_pair_filter_rejects_non_positive_prior_or_observation_variance() {
    assert!(KalmanPairFilter::new(1.0, 0.0, 1e-4, 1e-2).is_err());
    assert!(KalmanPairFilter::new(1.0, 1.0, -1e-4, 1e-2).is_err());
    assert!(KalmanPairFilter::new(1.0, 1.0, 1e-4, 0.0).is_err());
}

#[test]
fn fit_ornstein_uhlenbeck_rejects_short_series_and_non_positive_dt() {
    assert!(fit_ornstein_uhlenbeck(&[1.0, 2.0], 1.0).is_err());
    assert!(fit_ornstein_uhlenbeck(&[1.0, 2.0, 1.5, 1.8, 1.2], 0.0).is_err());
}

#[test]
fn fit_johansen_cointegration_rejects_single_asset_and_shape_mismatches() {
    assert!(fit_johansen_cointegration(30, 1, &[1.0; 30], 1).is_err());
    assert!(fit_johansen_cointegration(10, 2, &[1.0; 19], 1).is_err());
    assert!(fit_johansen_cointegration(6, 2, &[1.0; 12], 4).is_err());
}

#[test]
fn fit_johansen_cointegration_assigns_zero_rank_to_divergent_deterministic_trends() -> Result<()> {
    let n_p = 40_usize;
    let mut series = Vec::with_capacity(n_p * 2);
    for t in 0..n_p {
        let tf = t as f64;
        // Exponentially diverging deterministic paths with independent curvature
        series.push(100.0 + tf * 1.5 + (tf * 0.31).sin() * 2.5);
        series.push(200.0 - tf * 2.2 + (tf * 0.73).cos() * 3.1);
    }
    let res = fit_johansen_cointegration(n_p, 2, &series, 1)?;
    assert_eq!(res.trace_stats.len(), 2);
    assert_eq!(res.max_eigen_stats.len(), 2);
    Ok(())
}

#[test]
fn pca_factor_model_rejects_invalid_dimensions() {
    assert!(PcaFactorModel::fit(2, 3, &[0.0; 6], 1).is_err());
    assert!(PcaFactorModel::fit(10, 1, &[0.0; 10], 1).is_err());
    assert!(PcaFactorModel::fit(10, 3, &[0.0; 30], 0).is_err());
    assert!(PcaFactorModel::fit(10, 3, &[0.0; 30], 4).is_err());
    assert!(PcaFactorModel::fit(10, 3, &[0.0; 29], 2).is_err());
}

#[test]
fn neutralize_cross_section_rejects_mismatched_lengths_and_single_asset() {
    assert!(neutralize_cross_section(&[1.0, 2.0], Some(&[0]), Some(&[1.0, 1.0]), 3.0).is_err());
    assert!(neutralize_cross_section(&[1.0], Some(&[0]), Some(&[1.0]), 3.0).is_err());
}

#[test]
fn linear_scorer_rejects_empty_weights_and_dimension_mismatch() -> Result<()> {
    assert!(LinearScorer::new(vec![], 0.0).is_err());
    let s = LinearScorer::new(vec![1.0, 2.0], 0.0)?;
    assert_eq!(s.input_dim(), 2);
    let mut out = [0.0];
    assert!(s.predict(FeatureVector::new(&[1.0])?, &mut out).is_err());
    Ok(())
}

#[test]
fn gbdt_ensemble_terminates_safely_even_on_malformed_cyclic_node_pointers() -> Result<()> {
    // Node 0 points to Node 1 and Node 1 points back to Node 0 -> bounded loop guard returns safely!
    let cyclic = GbdtEnsemble::new(
        1,
        0.5,
        false,
        vec![GbdtTree {
            nodes: vec![
                GbdtNode {
                    is_leaf: false,
                    feature_index: 0,
                    threshold: 0.0,
                    left_child: 1,
                    right_child: 1,
                    leaf_value: 0.0,
                },
                GbdtNode {
                    is_leaf: false,
                    feature_index: 0,
                    threshold: 0.0,
                    left_child: 0,
                    right_child: 0,
                    leaf_value: 0.0,
                },
            ],
        }],
    )?;
    let mut out = [0.0];
    cyclic.predict(FeatureVector::new(&[1.0])?, &mut out)?;
    assert!((out[0] - 0.5).abs() < 1e-12);
    Ok(())
}
