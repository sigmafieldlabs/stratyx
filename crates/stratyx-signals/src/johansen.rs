//! Johansen (1988, 1991) multi-asset ($N \ge 2$) VECM cointegration estimator, Trace and
//! Maximum-Eigenvalue test statistics, Osterwald-Lenum 95% critical values, and stationary basket
//! weight extraction (`U4`).

use nalgebra::{DMatrix, SymmetricEigen};
use serde::{Deserialize, Serialize};
use stratyx_core::{Error, Result};

/// Calibrated Johansen $N$-asset VECM cointegration test & basket construction output (`U4`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct JohansenCointegrationResult {
    /// Number of assets $N \ge 2$.
    pub n_assets: usize,
    /// Effective VECM sample length $M$ after differencing and lag conditioning.
    pub effective_obs: usize,
    /// Ordered canonical squared correlations $1 > \hat{\lambda}_1 \ge \dots \ge \hat{\lambda}_N \ge 0$.
    pub eigenvalues: Vec<f64>,
    /// Johansen Trace test statistics $\text{LR}_{\text{trace}}(r) = -M \sum_{i=r+1}^N \ln(1 - \hat{\lambda}_i)$
    /// for null hypotheses $H_0: \text{rank} \le r$ ($r = 0, \dots, N - 1$).
    pub trace_stats: Vec<f64>,
    /// 95% Osterwald-Lenum Trace critical values (restricted/unrestricted constant specification)
    /// corresponding to `trace_stats`.
    pub trace_crit_95: Vec<f64>,
    /// Johansen Maximum-Eigenvalue test statistics $\text{LR}_{\max}(r) = -M \ln(1 - \hat{\lambda}_{r+1})$
    /// for $H_0: \text{rank} = r$ vs $H_1: \text{rank} = r + 1$.
    pub max_eigen_stats: Vec<f64>,
    /// 95% Osterwald-Lenum Max-Eigen critical values corresponding to `max_eigen_stats`.
    pub max_eigen_crit_95: Vec<f64>,
    /// Estimated cointegrating rank at the 95% confidence level via sequential Trace testing.
    pub cointegrating_rank_95: usize,
    /// Row-major $N \times N$ matrix of cointegrating vectors (row `0` corresponds to $\hat{\lambda}_1$).
    pub cointegrating_vectors: Vec<f64>,
    /// Unit-gross-leverage (`sum(|w_i|) == 1`, `w_0 > 0`) weights of the strongest cointegrating basket.
    pub dominant_weights: Vec<f64>,
    /// Demeaned stationary spread series $s_t = \mathbf{w}^\top \mathbf{y}_t - \bar{s}$ (length `n_periods`).
    pub stationary_spread: Vec<f64>,
}

/// Osterwald-Lenum (1992) Table 1 / MacKinnon-Haug-Michelis (1999) 95% Trace & Max-Eigen critical
/// values with intercept as a function of $p = N - r$ remaining stochastic trends.
const fn critical_values_95(p_remaining: usize) -> (f64, f64) {
    match p_remaining {
        1 => (3.8415, 3.8415),
        2 => (15.4947, 14.2646),
        3 => (29.7971, 21.1316),
        4 => (47.8561, 27.5843),
        5 => (69.8189, 33.8769),
        6 => (95.7537, 40.0776),
        _ => {
            // Quadratic Osterwald-Lenum asymptotic approximation for p >= 7
            let p = p_remaining as f64;
            let trace = 2.0 * p * p + 4.1 * p + 1.5;
            let max_eig = 6.2 * p + 2.9;
            (trace, max_eig)
        }
    }
}

/// Fits Johansen (1991) $N$-asset VECM cointegration on a row-major `n_periods × n_assets` price
/// or log-price matrix `series` with `ar_diff_lags` short-run $\Delta Y_{t-j}$ lags (`0..=4`).
///
/// # Errors
///
/// Returns [`Error::Validation`] if `n_assets < 2`, `n_periods < 2 * n_assets + ar_diff_lags + 6`,
/// `series` length mismatches, or covariance matrices are singular.
pub fn fit_johansen_cointegration(
    n_periods: usize,
    n_assets: usize,
    series: &[f64],
    ar_diff_lags: usize,
) -> Result<JohansenCointegrationResult> {
    let lags = ar_diff_lags.min(4);
    if n_assets < 2 || n_periods < 2 * n_assets + lags + 6 {
        return Err(Error::invalid(
            "johansen.shape",
            "requires n_assets >= 2 and n_periods >= 2 * n_assets + ar_diff_lags + 6",
        ));
    }
    if series.len() != n_periods.saturating_mul(n_assets) || series.iter().any(|v| !v.is_finite()) {
        return Err(Error::invalid(
            "johansen.series",
            "series must be finite with length n_periods * n_assets",
        ));
    }

    // Effective VECM observations t = (1 + lags) .. n_periods -> M = n_periods - 1 - lags
    let start_t = 1 + lags;
    let m = n_periods - start_t;
    let mf = m as f64;

    let mut dy = DMatrix::<f64>::zeros(m, n_assets);
    let mut y_lag = DMatrix::<f64>::zeros(m, n_assets);
    // Regressors Z: intercept column 1.0 + `lags * n_assets` lagged differences
    let z_cols = 1 + lags * n_assets;
    let mut z = DMatrix::<f64>::zeros(m, z_cols);

    for row in 0..m {
        let t = start_t + row;
        z[(row, 0)] = 1.0;
        for c in 0..n_assets {
            let cur = series[t * n_assets + c];
            let prev = series[(t - 1) * n_assets + c];
            dy[(row, c)] = cur - prev;
            y_lag[(row, c)] = prev;
        }
        for l in 1..=lags {
            for c in 0..n_assets {
                let d_prev = series[(t - l) * n_assets + c] - series[(t - l - 1) * n_assets + c];
                z[(row, 1 + (l - 1) * n_assets + c)] = d_prev;
            }
        }
    }

    // Concentrate out Z (intercept + lagged differences) via QR projection: R0 = dy - Z * (Z^+ dy), R1 = y_lag - Z * (Z^+ y_lag)
    let zt_z = z.transpose() * &z + DMatrix::<f64>::identity(z_cols, z_cols) * 1e-12;
    let Some(zt_z_inv) = zt_z.try_inverse() else {
        return Err(Error::invalid(
            "johansen.conditioning",
            "short-run lag regressor matrix is singular",
        ));
    };
    let proj_dy = &z * (&zt_z_inv * (z.transpose() * &dy));
    let proj_y1 = &z * (&zt_z_inv * (z.transpose() * &y_lag));
    let r0 = dy - proj_dy;
    let r1 = y_lag - proj_y1;

    let ridge = DMatrix::<f64>::identity(n_assets, n_assets) * 1e-10;
    let s00 = (r0.transpose() * &r0) / mf + &ridge;
    let s11 = (r1.transpose() * &r1) / mf + &ridge;
    let s01 = (r0.transpose() * &r1) / mf;
    let s10 = s01.transpose();

    let Some(s00_inv) = s00.try_inverse() else {
        return Err(Error::invalid(
            "johansen.s00",
            "innovation covariance matrix S00 is singular",
        ));
    };
    let Some(chol_s11) = s11.clone().cholesky() else {
        return Err(Error::invalid(
            "johansen.s11",
            "level moment matrix S11 is not positive definite",
        ));
    };
    let l = chol_s11.l();
    let Some(l_inv) = l.try_inverse() else {
        return Err(Error::invalid(
            "johansen.cholesky",
            "Cholesky factor L of S11 is not invertible",
        ));
    };

    // Symmetric PSD canonical correlation matrix: A = L^-1 * S10 * S00^-1 * S01 * (L^-1)^T
    let mid = &l_inv * &s10 * &s00_inv * &s01 * l_inv.transpose();
    let sym_a = (&mid + mid.transpose()) * 0.5;
    let eig = SymmetricEigen::new(sym_a);

    // Transform eigenvectors back to original asset coordinates: V = (L^-1)^T * U
    let raw_betas = l_inv.transpose() * eig.eigenvectors;

    let mut order: Vec<usize> = (0..n_assets).collect();
    order.sort_by(|&a, &b| eig.eigenvalues[b].total_cmp(&eig.eigenvalues[a]));

    let mut eigenvalues = Vec::with_capacity(n_assets);
    let mut cointegrating_vectors = Vec::with_capacity(n_assets * n_assets);
    for &idx in &order {
        let lam = eig.eigenvalues[idx].clamp(0.0, 1.0 - 1e-12);
        eigenvalues.push(lam);
        let col = raw_betas.column(idx);
        let sign = if col[0] >= 0.0 { 1.0 } else { -1.0 };
        let gross: f64 = col.iter().map(|v| v.abs()).sum::<f64>().max(1e-15);
        for r in 0..n_assets {
            cointegrating_vectors.push(sign * col[r] / gross);
        }
    }

    let mut trace_stats = Vec::with_capacity(n_assets);
    let mut trace_crit_95 = Vec::with_capacity(n_assets);
    let mut max_eigen_stats = Vec::with_capacity(n_assets);
    let mut max_eigen_crit_95 = Vec::with_capacity(n_assets);

    for r in 0..n_assets {
        let trace: f64 = eigenvalues[r..]
            .iter()
            .map(|&lam| -mf * libm::log(1.0 - lam))
            .sum();
        let max_eig = -mf * libm::log(1.0 - eigenvalues[r]);
        let (tc, mc) = critical_values_95(n_assets - r);
        trace_stats.push(trace);
        trace_crit_95.push(tc);
        max_eigen_stats.push(max_eig);
        max_eigen_crit_95.push(mc);
    }

    let mut rank_95 = 0_usize;
    for r in 0..n_assets {
        if trace_stats[r] > trace_crit_95[r] {
            rank_95 = r + 1;
        } else {
            break;
        }
    }

    let dominant_weights = cointegrating_vectors[0..n_assets].to_vec();
    let mut raw_spread = Vec::with_capacity(n_periods);
    for t in 0..n_periods {
        let mut s = 0.0_f64;
        for c in 0..n_assets {
            s += dominant_weights[c] * series[t * n_assets + c];
        }
        raw_spread.push(s);
    }
    let mean_s = raw_spread.iter().sum::<f64>() / (n_periods as f64);
    let stationary_spread = raw_spread.into_iter().map(|s| s - mean_s).collect();

    Ok(JohansenCointegrationResult {
        n_assets,
        effective_obs: m,
        eigenvalues,
        trace_stats,
        trace_crit_95,
        max_eigen_stats,
        max_eigen_crit_95,
        cointegrating_rank_95: rank_95,
        cointegrating_vectors,
        dominant_weights,
        stationary_spread,
    })
}

#[cfg(test)]
mod tests {
    use stratyx_core::Result;

    use crate::fit_johansen_cointegration;

    #[test]
    fn johansen_detects_three_leg_cointegrated_triplet_and_recovers_hedge_weights() -> Result<()> {
        // Generate T = 240 steps of a 3-asset system driven by 2 independent random walks f1, f2
        // and 1 stationary cointegrating relation: y0 - 0.6 * y1 - 0.4 * y2 = u_t (AR(1) rho = 0.35)!
        // True cointegrating rank r == 1, and true unit-L1 weights proportional to [1, -0.6, -0.4] / 2 = [0.5, -0.3, -0.2]!
        let n_periods = 240;
        let mut f1 = 100.0_f64;
        let mut f2 = 50.0_f64;
        let mut u = 0.0_f64;
        let mut rng = 0x1234_5678_9ABC_DEF0_u64;
        let mut next_norm = || -> f64 {
            rng = rng
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            let a = ((rng >> 32) as f64) / (u32::MAX as f64) - 0.5;
            rng = rng
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            let b = ((rng >> 32) as f64) / (u32::MAX as f64) - 0.5;
            (a + b) * 1.2
        };

        let mut series = Vec::with_capacity(n_periods * 3);
        for _ in 0..n_periods {
            f1 += next_norm();
            f2 += next_norm() * 0.8;
            u = 0.35 * u + next_norm() * 0.15;
            let y1 = f1;
            let y2 = f2;
            let y0 = 0.6 * y1 + 0.4 * y2 + u;
            series.extend_from_slice(&[y0, y1, y2]);
        }

        let res = fit_johansen_cointegration(n_periods, 3, &series, 1)?;
        assert!(res.cointegrating_rank_95 >= 1);
        assert!(res.trace_stats[0] > res.trace_crit_95[0]);
        assert!(res.max_eigen_stats[0] > res.max_eigen_crit_95[0]);
        // Recovered dominant weights match [0.5, -0.3, -0.2] within tight finite-sample tolerance!
        assert!((res.dominant_weights[0] - 0.50).abs() < 0.05);
        assert!((res.dominant_weights[1] - (-0.30)).abs() < 0.05);
        assert!((res.dominant_weights[2] - (-0.20)).abs() < 0.05);
        Ok(())
    }
}
