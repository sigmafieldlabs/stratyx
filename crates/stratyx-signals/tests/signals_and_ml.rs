//! Focused microstructure signal, econometrics (`Kalman`, `OU`, `Johansen VECM`, `PCA`), and
//! zero-GIL machine-learning (`GBDT`, causal `TCN`, `ONNX`) tests for `stratyx-signals` (`U8`).

use stratyx_book::{BookLevel, TopOfBook};
use stratyx_core::{LotQty, PriceTicks, Result, UnixNanos};
use stratyx_signals::{
    ActivationKind, CusumFilter, DenseLayerSpec, FeatureVector, GbdtEnsemble, GbdtNode, GbdtTree,
    HawkesIntensity, HayashiYoshidaCovariance, IrregularEwma, KalmanPairFilter, LinearScorer,
    ModelInference, MultiHawkesProcess, MultiLevelOfi, NeuralSequenceModel, OnlineKyleLambda,
    OrderFlowImbalance, PcaFactorModel, StreamingAtr, StreamingRsi, TemporalConv1dSpec,
    VpinTracker, fit_hawkes_mle, fit_johansen_cointegration, fit_ornstein_uhlenbeck,
    fractional_diff_weights, neutralize_cross_section, roll_implied_spread,
};

fn tob(bid_px: i64, bid_q: i64, ask_px: i64, ask_q: i64) -> TopOfBook {
    TopOfBook {
        bid: BookLevel {
            price: PriceTicks(bid_px),
            total_qty: LotQty(bid_q),
            order_count: 1,
        },
        ask: BookLevel {
            price: PriceTicks(ask_px),
            total_qty: LotQty(ask_q),
            order_count: 1,
        },
    }
}

#[test]
fn l1_and_multilevel_ofi_measure_net_queue_additions_and_price_shifts() -> Result<()> {
    let mut ofi = OrderFlowImbalance::new();
    assert_eq!(ofi.update(tob(100, 50, 102, 50)), 0);
    // Bid queue increases by +30 -> positive +30 OFI!
    assert_eq!(ofi.update(tob(100, 80, 102, 50)), 30);

    let mut mofi = MultiLevelOfi::new(2, 0.5);
    let b0 = [
        BookLevel {
            price: PriceTicks(100),
            total_qty: LotQty(50),
            order_count: 1,
        },
        BookLevel {
            price: PriceTicks(99),
            total_qty: LotQty(50),
            order_count: 1,
        },
    ];
    let a0 = [
        BookLevel {
            price: PriceTicks(101),
            total_qty: LotQty(50),
            order_count: 1,
        },
        BookLevel {
            price: PriceTicks(102),
            total_qty: LotQty(50),
            order_count: 1,
        },
    ];
    let _ = mofi.update(&b0, &a0);
    let mut b1 = b0;
    b1[1].total_qty = LotQty(90); // +40 at L2 weighted 0.5 -> +20.0!
    assert!((mofi.update(&b1, &a0) - 20.0).abs() < 1e-9);
    Ok(())
}

#[test]
fn online_kyle_lambda_and_roll_implied_spread_recover_microstructure_impact() -> Result<()> {
    let mut kyle = OnlineKyleLambda::new(0.98)?;
    for k in 1..=30 {
        let flow = if k % 2 == 0 { 100.0 } else { -100.0 };
        let _ = kyle.update(flow, 0.025 * flow);
    }
    assert!((kyle.lambda() - 0.025).abs() < 1e-3);

    // Alternating bid-ask bounce +1, -1, +1, -1 implies positive Roll effective spread!
    let prices = [100.0, 101.0, 100.0, 101.0, 100.0, 101.0, 100.0];
    assert!(roll_implied_spread(&prices) > 0.5);
    Ok(())
}

#[test]
fn vpin_tracker_distinguishes_balanced_two_sided_flow_from_one_sided_toxic_flow() -> Result<()> {
    let mut balanced = VpinTracker::new(100.0, 0.2)?;
    let mut toxic = VpinTracker::new(100.0, 0.2)?;
    for _ in 0..10 {
        let _ = balanced.on_bucket(50.0, 50.0);
        let _ = toxic.on_bucket(95.0, 5.0);
    }
    assert!(toxic.current() > balanced.current() + 0.4);
    Ok(())
}

#[test]
fn hawkes_intensity_multihawkes_and_ozaki_mle_enforce_subcritical_branching() -> Result<()> {
    assert!(HawkesIntensity::new(1.0, 3.0, 2.0).is_err()); // alpha >= beta unstable!
    let mut hk = HawkesIntensity::new(1.0, 0.8, 2.0)?;
    let i1 = hk.on_arrival(UnixNanos(1_000_000_000));
    assert!(i1 > 1.0);

    let mut mhk = MultiHawkesProcess::new(vec![1.0, 1.0], vec![0.4, 0.3, 0.2, 0.4], 2.0)?;
    let mut out = [0.0; 2];
    mhk.on_event(0, UnixNanos(1_000), &mut out)?;
    assert!(out[0] > 1.3 && out[1] > 1.1); // cross-excitation on channel 1!

    // Non-monotonic timestamps rejected by fit_hawkes_mle
    assert!(
        fit_hawkes_mle(&[
            UnixNanos(100),
            UnixNanos(50),
            UnixNanos(200),
            UnixNanos(300),
            UnixNanos(400),
            UnixNanos(500),
            UnixNanos(600),
            UnixNanos(700),
        ])
        .is_err()
    );

    let mut clustered = Vec::new();
    for c in 0..20_u64 {
        let b = c * 1_000_000_000;
        clustered.extend([
            UnixNanos(b + 1_000_000),
            UnixNanos(b + 8_000_000),
            UnixNanos(b + 20_000_000),
        ]);
    }
    let fit = fit_hawkes_mle(&clustered)?;
    assert!(fit.branching_ratio > 0.1 && fit.branching_ratio < 1.0);
    assert!(fit.into_tracker().is_ok());
    Ok(())
}

#[test]
fn irregular_ewma_hayashi_yoshida_rsi_atr_cusum_and_fracdiff_behave_accurately() -> Result<()> {
    let mut ewma = IrregularEwma::new(1.0)?;
    assert_eq!(ewma.update(UnixNanos(0), 100.0), 100.0);
    // After exact 1.0s half-life toward 200.0 -> exact midpoint 150.0!
    let v = ewma.update(UnixNanos(1_000_000_000), 200.0);
    assert!((v - 150.0).abs() < 1e-9);

    // Asynchronous staggered ticks on two positively co-moving assets -> positive HY correlation!
    let mut hy = HayashiYoshidaCovariance::new();
    for k in 0..15_u64 {
        let lvl = 100.0 + (k as f64) * 0.5;
        hy.push_x(UnixNanos(k * 1_000), lvl);
        hy.push_y(UnixNanos(k * 1_000 + 400), lvl * 1.2);
    }
    let (_, _, cov, corr) = hy.compute();
    assert!(cov > 0.0 && corr > 0.85);

    let mut rsi = StreamingRsi::new(14);
    for p in 100..120 {
        let val = rsi.update(f64::from(p));
        assert!((0.0..=100.0).contains(&val));
    }

    let mut atr = StreamingAtr::new(14);
    assert!(atr.update(105.0, 99.0, 102.0) >= 6.0);

    let mut cusum = CusumFilter::new(2.0)?;
    assert_eq!(cusum.update(100.0), 0);
    assert_eq!(cusum.update(100.5), 0);
    assert_eq!(cusum.update(102.3), 1);

    let w = fractional_diff_weights(0.4, 1e-3, 64)?;
    assert!(w.len() > 2 && (w[0] - 1.0).abs() < 1e-12 && w[1] < 0.0);
    Ok(())
}

#[test]
fn kalman_ou_johansen_pca_and_cross_sectional_neutralization_recover_stat_arb_structure()
-> Result<()> {
    // 1. Kalman pair filter recovers true slope beta = 1.5
    let mut kf = KalmanPairFilter::new(1.0, 10.0, 1e-4, 1e-2)?;
    for t in 1..=50 {
        let x = 50.0 + f64::from(t) * 0.4;
        let _ = kf.update(x, 2.0 + 1.5 * x);
    }
    assert!((kf.state()[1] - 1.5).abs() < 0.08);

    // 2. Ornstein-Uhlenbeck MLE recovers positive kappa and finite half-life
    let mut ou_series = Vec::with_capacity(120);
    let mut s = 18.0;
    for t in 0..120 {
        ou_series.push(s);
        let noise = (((t * 17 + 5) % 19) as f64 - 9.0) * 0.04;
        s += 0.18 * (10.0 - s) + noise;
    }
    let ou = fit_ornstein_uhlenbeck(&ou_series, 1.0)?;
    assert!(ou.kappa > 0.05 && ou.half_life() > 0.0 && (ou.theta - 10.0).abs() < 0.8);

    // 3. Johansen 3-asset cointegration detects rank >= 1 on shared common random walk
    let n_p = 80_usize;
    let mut series = Vec::with_capacity(n_p * 3);
    let mut rw1 = 100.0;
    let mut rw2 = 50.0;
    for t in 0..n_p {
        rw1 += ((t * 7 % 11) as f64 - 5.0) * 0.3;
        rw2 += ((t * 13 % 9) as f64 - 4.0) * 0.25;
        let e1 = ((t % 3) as f64 - 1.0) * 0.08;
        let e2 = (((t + 1) % 3) as f64 - 1.0) * 0.08;
        series.extend([rw1 + e1, 2.0 * rw1 + 5.0 + e2, rw2]);
    }
    let joh = fit_johansen_cointegration(n_p, 3, &series, 1)?;
    assert!(joh.cointegrating_rank_95 >= 1);
    assert_eq!(joh.dominant_weights.len(), 3);

    // 4. Jacobi PCA extracts orthonormal factor loadings
    let pca = PcaFactorModel::fit(n_p, 3, &series, 2)?;
    let norm0: f64 = pca.loadings[0..3].iter().map(|v| v * v).sum();
    let dot01: f64 = pca.loadings[0..3]
        .iter()
        .zip(pca.loadings[3..6].iter())
        .map(|(a, b)| a * b)
        .sum();
    assert!((norm0 - 1.0).abs() < 1e-9 && dot01.abs() < 1e-9);

    // 5. Cross-sectional sector + beta neutralization yields zero sum & zero beta exposure
    let raw_sig = [1.2, -0.5, 0.8, 2.1, -1.0, 0.4];
    let sectors = [0_u32, 0, 0, 1, 1, 1];
    let betas = [1.1, 0.9, 1.3, 0.8, 1.2, 1.0];
    let neut = neutralize_cross_section(&raw_sig, Some(&sectors), Some(&betas), 3.0)?;
    let sum: f64 = neut.iter().sum();
    let beta_exp: f64 = neut.iter().zip(betas.iter()).map(|(w, b)| w * b).sum();
    assert!(sum.abs() < 1e-9 && beta_exp.abs() < 1e-9);
    Ok(())
}

#[test]
fn embedded_linear_gbdt_and_causal_tcn_neural_models_infer_without_future_leakage() -> Result<()> {
    assert!(FeatureVector::new(&[]).is_err());
    assert!(FeatureVector::new(&[1.0, f64::NAN]).is_err());

    let lin = LinearScorer::new(vec![0.5, -1.5], 0.25)?;
    let mut score = [0.0];
    lin.predict(FeatureVector::new(&[2.0, 1.0])?, &mut score)?;
    assert!((score[0] - (-0.25)).abs() < 1e-12);

    let gbdt = GbdtEnsemble::new(
        2,
        0.1,
        false,
        vec![GbdtTree {
            nodes: vec![
                GbdtNode {
                    is_leaf: false,
                    feature_index: 0,
                    threshold: 0.0,
                    left_child: 1,
                    right_child: 2,
                    leaf_value: 0.0,
                },
                GbdtNode {
                    is_leaf: true,
                    feature_index: 0,
                    threshold: 0.0,
                    left_child: 0,
                    right_child: 0,
                    leaf_value: -0.5,
                },
                GbdtNode {
                    is_leaf: true,
                    feature_index: 0,
                    threshold: 0.0,
                    left_child: 0,
                    right_child: 0,
                    leaf_value: 0.8,
                },
            ],
        }],
    )?;
    gbdt.predict(FeatureVector::new(&[1.0, 0.0])?, &mut score)?;
    assert!((score[0] - 0.9).abs() < 1e-12);

    // Causal Conv1d TCN: seq_len = 4, in_channels = 1, kernel = 2
    let tcn = NeuralSequenceModel::new(
        Some(TemporalConv1dSpec {
            seq_len: 4,
            in_channels: 1,
            out_channels: 1,
            kernel_size: 2,
            weights: vec![0.5, 0.5],
            bias: vec![0.0],
            activation: ActivationKind::Tanh,
        }),
        vec![DenseLayerSpec {
            in_dim: 1,
            out_dim: 1,
            weights: vec![1.0],
            bias: vec![0.0],
            activation: ActivationKind::Linear,
        }],
    )?;
    let mut s1 = [0.0];
    tcn.predict(FeatureVector::new(&[0.2, 0.4, 0.6, 0.8])?, &mut s1)?;
    assert!(s1[0] > 0.0);
    Ok(())
}
