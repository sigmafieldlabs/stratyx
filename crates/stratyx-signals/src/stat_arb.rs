//! Statistical arbitrage, Ornstein–Uhlenbeck (`OU`) MLE calibration, pure-Rust cyclic-Jacobi
//! `PcaFactorModel` eigenportfolio residual extraction, and cross-sectional neutralization (`SG02`–`SG03`).

use serde::{Deserialize, Serialize};
use stratyx_core::{Error, Result};

/// Stack-allocated 2-state (`[intercept, hedge_ratio]`) Joseph-form Kalman filter for pairs trading.
#[derive(Debug, Clone, Copy)]
pub struct KalmanPairFilter {
    state: [f64; 2],
    cov: [[f64; 2]; 2],
    process_var: f64,
    obs_var: f64,
}

impl KalmanPairFilter {
    /// Initializes a 2-state dynamic hedge-ratio filter (`y_t = alpha_t + beta_t * x_t + eps_t`).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if variances are non-positive.
    pub fn new(initial_beta: f64, prior_var: f64, process_var: f64, obs_var: f64) -> Result<Self> {
        if !(prior_var > 0.0 && process_var >= 0.0 && obs_var > 0.0) {
            return Err(Error::invalid(
                "kalman.variances",
                "prior_var > 0, process_var >= 0, and obs_var > 0 required",
            ));
        }
        Ok(Self {
            state: [0.0, initial_beta],
            cov: [[prior_var, 0.0], [0.0, prior_var]],
            process_var,
            obs_var,
        })
    }

    /// Returns current `[intercept, hedge_ratio]` state estimate.
    #[must_use]
    pub const fn state(&self) -> [f64; 2] {
        self.state
    }

    /// Processes observation `(x, y)` and returns standardized innovation z-score $e_t / \sqrt{S_t}$.
    pub fn update(&mut self, x: f64, y: f64) -> f64 {
        let p00 = self.cov[0][0] + self.process_var;
        let p01 = self.cov[0][1];
        let p10 = self.cov[1][0];
        let p11 = self.cov[1][1] + self.process_var;

        let y_hat = self.state[0] + self.state[1] * x;
        let innovation = y - y_hat;
        let s = p00 + x * (p01 + p10) + x * x * p11 + self.obs_var;
        let inv_s = 1.0 / s.max(1e-18);

        let k0 = (p00 + p01 * x) * inv_s;
        let k1 = (p10 + p11 * x) * inv_s;

        self.state[0] += k0 * innovation;
        self.state[1] += k1 * innovation;

        let a00 = 1.0 - k0;
        let a01 = -k0 * x;
        let a10 = -k1;
        let a11 = 1.0 - k1 * x;

        let ap00 = a00 * p00 + a01 * p10;
        let ap01 = a00 * p01 + a01 * p11;
        let ap10 = a10 * p00 + a11 * p10;
        let ap11 = a10 * p01 + a11 * p11;

        self.cov[0][0] = ap00 * a00 + ap01 * a01 + k0 * k0 * self.obs_var;
        self.cov[0][1] = ap00 * a10 + ap01 * a11 + k0 * k1 * self.obs_var;
        self.cov[1][0] = self.cov[0][1];
        self.cov[1][1] = ap10 * a10 + ap11 * a11 + k1 * k1 * self.obs_var;

        innovation * libm::sqrt(inv_s)
    }
}

/// Calibrated Ornstein–Uhlenbeck (`dX_t = kappa (theta - X_t) dt + sigma dW_t`) parameters.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct OuParameters {
    /// Mean-reversion speed $\kappa > 0$.
    pub kappa: f64,
    /// Long-run equilibrium spread level $\theta$.
    pub theta: f64,
    /// Diffusion volatility $\sigma > 0$.
    pub sigma: f64,
}

impl OuParameters {
    /// Mean-reversion half-life $\ln(2) / \kappa$.
    #[must_use]
    pub fn half_life(&self) -> f64 {
        core::f64::consts::LN_2 / self.kappa.max(1e-15)
    }

    /// Stationary spread standard deviation $\sigma / \sqrt{2 \kappa}$.
    #[must_use]
    pub fn stationary_std(&self) -> f64 {
        self.sigma / libm::sqrt((2.0 * self.kappa).max(1e-15))
    }

    /// Standardized stationary s-score $(x - \theta) / \sigma_{\text{stat}}$.
    #[must_use]
    pub fn s_score(&self, current_spread: f64) -> f64 {
        let sd = self.stationary_std();
        if sd <= 1e-15 {
            0.0
        } else {
            (current_spread - self.theta) / sd
        }
    }
}

/// Calibrates exact discrete-time Gaussian Maximum-Likelihood Ornstein–Uhlenbeck parameters from
/// uniformly spaced `spread_series` sampled every `dt` time units (`1.0 / 252.0` daily, `1.0` step).
///
/// # Errors
///
/// Returns [`Error::Validation`] if `spread_series.len() < 4`, `dt <= 0`, or the estimated AR(1)
/// slope $b \notin (0, 1)$ (series is non-stationary / non-mean-reverting).
pub fn fit_ornstein_uhlenbeck(spread_series: &[f64], dt: f64) -> Result<OuParameters> {
    if spread_series.len() < 4 || !(dt > 0.0 && dt.is_finite()) {
        return Err(Error::invalid(
            "ou_fit.inputs",
            "requires at least 4 observations and dt > 0",
        ));
    }
    let m = (spread_series.len() - 1) as f64;
    let mut sx = 0.0_f64;
    let mut sy = 0.0_f64;
    let mut sxx = 0.0_f64;
    let mut sxy = 0.0_f64;
    let mut syy = 0.0_f64;

    for idx in 0..spread_series.len() - 1 {
        let x = spread_series[idx];
        let y = spread_series[idx + 1];
        sx += x;
        sy += y;
        sxx += x * x;
        sxy += x * y;
        syy += y * y;
    }

    let denom = m * sxx - sx * sx;
    if denom.abs() <= 1e-18 {
        return Err(Error::invalid(
            "ou_fit.variance",
            "degenerate constant spread series",
        ));
    }
    let b = (m * sxy - sx * sy) / denom;
    if !(b > 0.0 && b < 1.0) {
        return Err(Error::invalid(
            "ou_fit.stationarity",
            "estimated AR(1) coefficient outside (0, 1): series does not exhibit mean reversion",
        ));
    }
    let a = (sy - b * sx) / m;
    let kappa = -libm::log(b) / dt;
    let theta = a / (1.0 - b);
    let rss = (syy - 2.0 * a * sy - 2.0 * b * sxy + m * a * a + 2.0 * a * b * sx + b * b * sxx)
        .max(1e-18);
    let var_eps = rss / m;
    let sigma = libm::sqrt(var_eps * (2.0 * kappa) / (1.0 - b * b));

    Ok(OuParameters {
        kappa,
        theta,
        sigma,
    })
}

/// Pure-Rust Statistical Factor (`PCA`) model fitted via cyclic-Jacobi symmetric eigendecomposition
/// for multi-asset statistical arbitrage residual extraction (`Avellaneda & Lee 2010`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PcaFactorModel {
    /// Number of assets $N$.
    pub n_assets: usize,
    /// Number of retained dominant factors $K \le N$.
    pub n_factors: usize,
    /// Asset return means (length $N$).
    pub asset_means: Vec<f64>,
    /// Asset return standard deviations (length $N$).
    pub asset_stds: Vec<f64>,
    /// Ordered top-$K$ correlation eigenvalues $\lambda_1 \ge \dots \ge \lambda_K$.
    pub eigenvalues: Vec<f64>,
    /// Row-major $K \times N$ orthonormal factor loadings (eigenvectors).
    pub loadings: Vec<f64>,
}

impl PcaFactorModel {
    /// Fits a standardized correlation PCA model extracting top `n_factors` eigenportfolios from a
    /// row-major `n_periods × n_assets` `returns` matrix.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `n_periods < 3`, `n_assets < 2`, or `n_factors` invalid.
    pub fn fit(
        n_periods: usize,
        n_assets: usize,
        returns: &[f64],
        n_factors: usize,
    ) -> Result<Self> {
        if n_periods < 3 || n_assets < 2 || n_factors == 0 || n_factors > n_assets {
            return Err(Error::invalid(
                "pca.shape",
                "requires n_periods >= 3, n_assets >= 2, and 1 <= n_factors <= n_assets",
            ));
        }
        if returns.len() != n_periods * n_assets {
            return Err(Error::invalid(
                "pca.returns",
                "returns length must equal n_periods * n_assets",
            ));
        }

        let t_f = n_periods as f64;
        let mut means = vec![0.0_f64; n_assets];
        for t in 0..n_periods {
            for i in 0..n_assets {
                means[i] += returns[t * n_assets + i];
            }
        }
        for m in &mut means {
            *m /= t_f;
        }

        let mut stds = vec![0.0_f64; n_assets];
        for t in 0..n_periods {
            for i in 0..n_assets {
                let d = returns[t * n_assets + i] - means[i];
                stds[i] += d * d;
            }
        }
        for s in &mut stds {
            *s = libm::sqrt((*s / ((n_periods - 1) as f64)).max(1e-18));
        }

        // Standardized correlation matrix C (N x N)
        let mut mat = vec![0.0_f64; n_assets * n_assets];
        let denom = (n_periods - 1) as f64;
        for i in 0..n_assets {
            mat[i * n_assets + i] = 1.0;
            for j in (i + 1)..n_assets {
                let mut acc = 0.0_f64;
                for t in 0..n_periods {
                    let zi = (returns[t * n_assets + i] - means[i]) / stds[i];
                    let zj = (returns[t * n_assets + j] - means[j]) / stds[j];
                    acc += zi * zj;
                }
                let c = (acc / denom).clamp(-1.0, 1.0);
                mat[i * n_assets + j] = c;
                mat[j * n_assets + i] = c;
            }
        }

        let (eig_vals, eig_vecs) = jacobi_symmetric_eigen(&mut mat, n_assets);
        let mut order: Vec<usize> = (0..n_assets).collect();
        order.sort_by(|&a, &b| eig_vals[b].total_cmp(&eig_vals[a]));

        let mut top_vals = Vec::with_capacity(n_factors);
        let mut loadings = Vec::with_capacity(n_factors * n_assets);
        for &col in order.iter().take(n_factors) {
            top_vals.push(eig_vals[col].max(0.0));
            // Deterministic sign convention: largest-magnitude entry positive
            let mut max_abs = 0.0_f64;
            let mut sign = 1.0_f64;
            for row in 0..n_assets {
                let v = eig_vecs[row * n_assets + col];
                if v.abs() > max_abs {
                    max_abs = v.abs();
                    sign = if v >= 0.0 { 1.0 } else { -1.0 };
                }
            }
            for row in 0..n_assets {
                loadings.push(sign * eig_vecs[row * n_assets + col]);
            }
        }

        Ok(Self {
            n_assets,
            n_factors,
            asset_means: means,
            asset_stds: stds,
            eigenvalues: top_vals,
            loadings,
        })
    }

    /// Computes idiosyncratic residual returns $\varepsilon = r - \text{diag}(\sigma) V_K V_K^\top z$
    /// removing top-$K$ systematic eigenportfolio components from `period_returns`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `period_returns.len() != n_assets`.
    pub fn extract_residuals(&self, period_returns: &[f64]) -> Result<Vec<f64>> {
        if period_returns.len() != self.n_assets {
            return Err(Error::invalid(
                "pca.period_returns",
                "length must equal n_assets",
            ));
        }
        let mut z: Vec<f64> = period_returns
            .iter()
            .enumerate()
            .map(|(i, &r)| (r - self.asset_means[i]) / self.asset_stds[i])
            .collect();

        for k in 0..self.n_factors {
            let row = &self.loadings[k * self.n_assets..(k + 1) * self.n_assets];
            let score: f64 = row.iter().zip(z.iter()).map(|(v, zi)| v * zi).sum();
            for i in 0..self.n_assets {
                z[i] -= score * row[i];
            }
        }

        Ok(z.into_iter()
            .enumerate()
            .map(|(i, res_z)| res_z * self.asset_stds[i])
            .collect())
    }
}

fn jacobi_symmetric_eigen(a: &mut [f64], n: usize) -> (Vec<f64>, Vec<f64>) {
    let mut v = vec![0.0_f64; n * n];
    for i in 0..n {
        v[i * n + i] = 1.0;
    }
    for _sweep in 0..64 {
        let mut off_norm = 0.0_f64;
        for p in 0..n {
            for q in (p + 1)..n {
                off_norm += a[p * n + q] * a[p * n + q];
            }
        }
        if off_norm <= 1e-24 {
            break;
        }
        for p in 0..n {
            for q in (p + 1)..n {
                let apq = a[p * n + q];
                if apq.abs() <= 1e-15 {
                    continue;
                }
                let app = a[p * n + p];
                let aqq = a[q * n + q];
                let tau = (aqq - app) / (2.0 * apq);
                let t = if tau >= 0.0 {
                    1.0 / (tau + libm::sqrt(1.0 + tau * tau))
                } else {
                    -1.0 / (-tau + libm::sqrt(1.0 + tau * tau))
                };
                let c = 1.0 / libm::sqrt(1.0 + t * t);
                let s = t * c;

                a[p * n + p] = app - t * apq;
                a[q * n + q] = aqq + t * apq;
                a[p * n + q] = 0.0;
                a[q * n + p] = 0.0;

                for r in 0..n {
                    if r != p && r != q {
                        let arp = a[r * n + p];
                        let arq = a[r * n + q];
                        a[r * n + p] = c * arp - s * arq;
                        a[p * n + r] = a[r * n + p];
                        a[r * n + q] = s * arp + c * arq;
                        a[q * n + r] = a[r * n + q];
                    }
                    let vrp = v[r * n + p];
                    let vrq = v[r * n + q];
                    v[r * n + p] = c * vrp - s * vrq;
                    v[r * n + q] = s * vrp + c * vrq;
                }
            }
        }
    }
    let vals = (0..n).map(|i| a[i * n + i]).collect();
    (vals, v)
}

/// Cross-sectionally winsorizes (`clip_z`), demeans by optional integer `group_ids` (e.g. GICS
/// sectors), orthogonalizes against optional `market_betas`, and standardizes to unit variance.
///
/// # Errors
///
/// Returns [`Error::Validation`] if slice lengths mismatch or `raw_scores.len() < 2`.
pub fn neutralize_cross_section(
    raw_scores: &[f64],
    group_ids: Option<&[u32]>,
    market_betas: Option<&[f64]>,
    clip_z: f64,
) -> Result<Vec<f64>> {
    let n = raw_scores.len();
    if n < 2 || !(clip_z > 0.0 && clip_z.is_finite()) {
        return Err(Error::invalid(
            "neutralize.inputs",
            "requires at least 2 assets and clip_z > 0",
        ));
    }
    if group_ids.is_some_and(|g| g.len() != n) || market_betas.is_some_and(|b| b.len() != n) {
        return Err(Error::invalid(
            "neutralize.lengths",
            "group_ids and market_betas must match raw_scores length",
        ));
    }

    let nf = n as f64;
    let mean0 = raw_scores.iter().sum::<f64>() / nf;
    let std0 = libm::sqrt(
        (raw_scores
            .iter()
            .map(|x| (x - mean0) * (x - mean0))
            .sum::<f64>()
            / nf)
            .max(1e-18),
    );
    let mut alpha: Vec<f64> = raw_scores
        .iter()
        .map(|&x| ((x - mean0) / std0).clamp(-clip_z, clip_z))
        .collect();

    // Sector / group demeaning
    if let Some(groups) = group_ids {
        let mut unique: Vec<u32> = groups.to_vec();
        unique.sort_unstable();
        unique.dedup();
        for g in unique {
            let mut sum = 0.0_f64;
            let mut cnt = 0_usize;
            for i in 0..n {
                if groups[i] == g {
                    sum += alpha[i];
                    cnt += 1;
                }
            }
            if cnt > 0 {
                let g_mean = sum / (cnt as f64);
                for i in 0..n {
                    if groups[i] == g {
                        alpha[i] -= g_mean;
                    }
                }
            }
        }
    } else {
        let m = alpha.iter().sum::<f64>() / nf;
        for v in &mut alpha {
            *v -= m;
        }
    }

    // Beta orthogonalization: alpha <- alpha - (cov(alpha, beta_centered) / var(beta_centered)) * beta_centered
    if let Some(betas) = market_betas {
        let b_mean = betas.iter().sum::<f64>() / nf;
        let mut num = 0.0_f64;
        let mut den = 0.0_f64;
        for i in 0..n {
            let bc = betas[i] - b_mean;
            num += alpha[i] * bc;
            den += bc * bc;
        }
        if den > 1e-15 {
            let slope = num / den;
            for i in 0..n {
                alpha[i] -= slope * (betas[i] - b_mean);
            }
        }
    }

    // Final z-score standardization
    let m_fin = alpha.iter().sum::<f64>() / nf;
    let s_fin =
        libm::sqrt((alpha.iter().map(|x| (x - m_fin) * (x - m_fin)).sum::<f64>() / nf).max(1e-18));
    for v in &mut alpha {
        *v = (*v - m_fin) / s_fin;
    }
    Ok(alpha)
}
