//! High-frequency order-flow imbalance (`OFI` & multi-level `OFI`), online Kyle's $\lambda$,
//! Roll implied spread, univariate & multi-dimensional Hawkes processes, and `VPIN` (`SG01`).

use serde::{Deserialize, Serialize};
use stratyx_book::{BookLevel, TopOfBook};
use stratyx_core::{Error, Result, UnixNanos};

/// Streaming Cont–Kukanov–Stoikov (2014) Level-1 Order Flow Imbalance (`OFI`) calculator.
#[derive(Debug, Clone, Default)]
pub struct OrderFlowImbalance {
    prev_bbo: Option<TopOfBook>,
}

impl OrderFlowImbalance {
    /// Creates an uninitialized [`OrderFlowImbalance`] tracker.
    #[must_use]
    pub const fn new() -> Self {
        Self { prev_bbo: None }
    }

    /// Updates state with `next` BBO and returns the signed lot-unit `OFI` increment $e_n$.
    pub fn update(&mut self, next: TopOfBook) -> i64 {
        let Some(prev) = self.prev_bbo.replace(next) else {
            return 0;
        };
        level_ofi_delta(prev.bid, next.bid, prev.ask, next.ask)
    }
}

#[inline]
fn level_ofi_delta(
    prev_bid: BookLevel,
    next_bid: BookLevel,
    prev_ask: BookLevel,
    next_ask: BookLevel,
) -> i64 {
    let bid_delta = if next_bid.price.0 > prev_bid.price.0 {
        next_bid.total_qty.0
    } else if next_bid.price.0 == prev_bid.price.0 {
        next_bid.total_qty.0.saturating_sub(prev_bid.total_qty.0)
    } else {
        -prev_bid.total_qty.0
    };
    let ask_delta = if next_ask.price.0 < prev_ask.price.0 {
        next_ask.total_qty.0
    } else if next_ask.price.0 == prev_ask.price.0 {
        next_ask.total_qty.0.saturating_sub(prev_ask.total_qty.0)
    } else {
        -prev_ask.total_qty.0
    };
    bid_delta.saturating_sub(ask_delta)
}

/// Depth-weighted Multi-Level Order Flow Imbalance (`L1..=L10`) capturing deeper queue pressure.
#[derive(Debug, Clone)]
pub struct MultiLevelOfi {
    depth: usize,
    level_decay: f64,
    prev_bids: Vec<BookLevel>,
    prev_asks: Vec<BookLevel>,
    initialized: bool,
}

impl MultiLevelOfi {
    /// Creates a [`MultiLevelOfi`] over top `depth` levels (`1..=10`) with weight `decay^m`.
    #[must_use]
    pub fn new(depth: usize, level_decay: f64) -> Self {
        let d = depth.clamp(1, 10);
        Self {
            depth: d,
            level_decay: level_decay.clamp(0.05, 1.0),
            prev_bids: vec![BookLevel::default(); d],
            prev_asks: vec![BookLevel::default(); d],
            initialized: false,
        }
    }

    /// Updates from top `bids` and `asks` depth slices and returns weighted multi-level `OFI`.
    pub fn update(&mut self, bids: &[BookLevel], asks: &[BookLevel]) -> f64 {
        let k = self.depth.min(bids.len()).min(asks.len());
        if k == 0 {
            return 0.0;
        }
        if !self.initialized {
            self.prev_bids[..k].copy_from_slice(&bids[..k]);
            self.prev_asks[..k].copy_from_slice(&asks[..k]);
            self.initialized = true;
            return 0.0;
        }
        let mut weighted_sum = 0.0_f64;
        let mut w = 1.0_f64;
        for m in 0..k {
            let pb = self.prev_bids[m];
            let pa = self.prev_asks[m];
            let nb = bids[m];
            let na = asks[m];
            let e_m = level_ofi_delta(pb, nb, pa, na);
            weighted_sum += w * (e_m as f64);
            w *= self.level_decay;
        }
        self.prev_bids[..k].copy_from_slice(&bids[..k]);
        self.prev_asks[..k].copy_from_slice(&asks[..k]);
        weighted_sum
    }
}

/// Streaming exponentially weighted Kyle's $\lambda$ price-impact estimator ($\Delta P = \lambda \cdot \text{OFI}$).
#[derive(Debug, Clone, Copy)]
pub struct OnlineKyleLambda {
    decay: f64,
    cov_ofi_dp: f64,
    var_ofi: f64,
    var_dp: f64,
}

impl OnlineKyleLambda {
    /// Creates a streaming [`OnlineKyleLambda`] with EWMA forgetting factor `decay` in `(0, 1)`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `decay` lies outside `(0.0, 1.0)`.
    pub fn new(decay: f64) -> Result<Self> {
        if !(decay > 0.0 && decay < 1.0) {
            return Err(Error::invalid("kyle_lambda.decay", "must lie in (0, 1)"));
        }
        Ok(Self {
            decay,
            cov_ofi_dp: 0.0,
            var_ofi: 0.0,
            var_dp: 0.0,
        })
    }

    /// Updates moments with `(ofi, delta_mid_ticks)` and returns current $\hat{\lambda}$ (`ticks / lot`).
    pub fn update(&mut self, ofi: f64, delta_mid_ticks: f64) -> f64 {
        let a = self.decay;
        self.cov_ofi_dp = (1.0 - a) * self.cov_ofi_dp + a * (ofi * delta_mid_ticks);
        self.var_ofi = (1.0 - a) * self.var_ofi + a * (ofi * ofi);
        self.var_dp = (1.0 - a) * self.var_dp + a * (delta_mid_ticks * delta_mid_ticks);
        self.lambda()
    }

    /// Current estimated Kyle's $\lambda$.
    #[must_use]
    pub fn lambda(&self) -> f64 {
        if self.var_ofi <= 1e-18 {
            0.0
        } else {
            self.cov_ofi_dp / self.var_ofi
        }
    }

    /// Instantaneous explanatory $R^2 \in [0, 1]$ of order flow on mid-price changes.
    #[must_use]
    pub fn r_squared(&self) -> f64 {
        let denom = self.var_ofi * self.var_dp;
        if denom <= 1e-18 {
            0.0
        } else {
            ((self.cov_ofi_dp * self.cov_ofi_dp) / denom).clamp(0.0, 1.0)
        }
    }
}

/// Computes Roll (1984) implied effective bid-ask spread $2 \sqrt{\max(0, -\text{Cov}(\Delta P_t, \Delta P_{t-1}))}$.
#[must_use]
pub fn roll_implied_spread(price_changes: &[f64]) -> f64 {
    if price_changes.len() < 3 {
        return 0.0;
    }
    let n = (price_changes.len() - 1) as f64;
    let mean = price_changes.iter().sum::<f64>() / (price_changes.len() as f64);
    let mut serial_cov = 0.0_f64;
    for idx in 1..price_changes.len() {
        serial_cov += (price_changes[idx] - mean) * (price_changes[idx - 1] - mean);
    }
    serial_cov /= n;
    if serial_cov >= 0.0 {
        0.0
    } else {
        2.0 * libm::sqrt(-serial_cov)
    }
}

/// $O(1)$ recursive univariate exponential Hawkes process $\lambda(t) = \mu + R(t)$.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct HawkesIntensity {
    mu: f64,
    alpha: f64,
    beta: f64,
    excitation: f64,
    last_ts: Option<UnixNanos>,
}

impl HawkesIntensity {
    /// Constructs a stationary exponential Hawkes tracker (`0 <= alpha < beta`, `mu >= 0`).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if parameters are negative or non-stationary (`alpha >= beta`).
    pub fn new(mu: f64, alpha: f64, beta: f64) -> Result<Self> {
        if !(mu >= 0.0 && mu.is_finite()) {
            return Err(Error::invalid(
                "hawkes.mu",
                "baseline mu must be finite and >= 0",
            ));
        }
        if !(alpha >= 0.0 && beta > alpha && beta.is_finite()) {
            return Err(Error::invalid(
                "hawkes.stability",
                "requires 0 <= alpha < beta for stationary branching ratio",
            ));
        }
        Ok(Self {
            mu,
            alpha,
            beta,
            excitation: 0.0,
            last_ts: None,
        })
    }

    /// Decays intensity to `ts` without recording an arrival and returns $\lambda(t)$.
    #[must_use]
    pub fn intensity_at(&self, ts: UnixNanos) -> f64 {
        match self.last_ts {
            None => self.mu,
            Some(prev) => {
                let dt_sec = (ts.saturating_duration_since(prev) as f64) * 1e-9;
                self.mu + self.excitation * libm::exp(-self.beta * dt_sec)
            }
        }
    }

    /// Records a point-process arrival at `ts` and returns post-jump intensity $\lambda(t^+)$.
    pub fn on_arrival(&mut self, ts: UnixNanos) -> f64 {
        if let Some(prev) = self.last_ts {
            let dt_sec = (ts.saturating_duration_since(prev) as f64) * 1e-9;
            self.excitation *= libm::exp(-self.beta * dt_sec);
        }
        self.excitation += self.alpha;
        self.last_ts = Some(ts);
        self.mu + self.excitation
    }
}

/// $M$-dimensional mutually-exciting exponential Hawkes process (`BuyTrade`, `SellTrade`, `BidCancel`, `AskCancel`)
/// with $O(M^2)$ recursive state update:
/// $$\lambda_m(t) = \mu_m + \sum_{n=0}^{M-1} R_{m,n}(t).$$
#[derive(Debug, Clone)]
pub struct MultiHawkesProcess {
    dim: usize,
    mu: Vec<f64>,
    alpha: Vec<f64>,
    beta: f64,
    excitation: Vec<f64>,
    last_ts: Option<UnixNanos>,
}

impl MultiHawkesProcess {
    /// Constructs a stationary `dim`-dimensional Hawkes process sharing decay rate `beta > 0`
    /// with row-major `dim × dim` cross-excitation matrix `alpha`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if dimensions mismatch or maximum row branching ratio $\ge 1$.
    pub fn new(mu: Vec<f64>, alpha: Vec<f64>, beta: f64) -> Result<Self> {
        let dim = mu.len();
        if dim == 0 || alpha.len() != dim * dim || !(beta > 0.0 && beta.is_finite()) {
            return Err(Error::invalid(
                "multi_hawkes.shape",
                "mu must be non-empty, alpha length == dim*dim, and beta > 0",
            ));
        }
        if mu.iter().any(|&m| m < 0.0 || !m.is_finite())
            || alpha.iter().any(|&a| a < 0.0 || !a.is_finite())
        {
            return Err(Error::invalid(
                "multi_hawkes.non_negative",
                "mu and alpha entries must be finite and >= 0",
            ));
        }
        for row in 0..dim {
            let row_branching: f64 = alpha[row * dim..(row + 1) * dim]
                .iter()
                .map(|&a| a / beta)
                .sum();
            if row_branching >= 1.0 {
                return Err(Error::invalid(
                    "multi_hawkes.spectral_radius",
                    "row branching ratio sum(alpha_mn / beta) must be < 1.0 for stationarity",
                ));
            }
        }
        Ok(Self {
            dim,
            mu,
            alpha,
            beta,
            excitation: vec![0.0; dim],
            last_ts: None,
        })
    }

    /// Records an arrival on channel `event_dim` (`0..dim`) at `ts` and writes post-jump
    /// intensities into `out_intensities`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `event_dim >= dim` or `out_intensities.len() < dim`.
    pub fn on_event(
        &mut self,
        event_dim: usize,
        ts: UnixNanos,
        out_intensities: &mut [f64],
    ) -> Result<()> {
        if event_dim >= self.dim || out_intensities.len() < self.dim {
            return Err(Error::invalid(
                "multi_hawkes.event_dim",
                "event_dim out of bounds or out_intensities slice too small",
            ));
        }
        if let Some(prev) = self.last_ts {
            let dt_sec = (ts.saturating_duration_since(prev) as f64) * 1e-9;
            let decay = libm::exp(-self.beta * dt_sec);
            for r in &mut self.excitation {
                *r *= decay;
            }
        }
        for m in 0..self.dim {
            self.excitation[m] += self.alpha[m * self.dim + event_dim];
            out_intensities[m] = self.mu[m] + self.excitation[m];
        }
        self.last_ts = Some(ts);
        Ok(())
    }
}

/// Rolling Volume-Synchronized Probability of Informed Trading (`VPIN`) bucket summary.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct VpinTracker {
    bucket_volume: f64,
    ewma_toxicity: f64,
    decay: f64,
}

impl VpinTracker {
    /// Creates a streaming [`VpinTracker`] with positive `bucket_volume` and EWMA `decay` in `(0, 1)`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `bucket_volume <= 0` or `decay` is outside `(0, 1)`.
    pub fn new(bucket_volume: f64, decay: f64) -> Result<Self> {
        if !(bucket_volume > 0.0 && bucket_volume.is_finite()) {
            return Err(Error::invalid("vpin.bucket_volume", "must be > 0"));
        }
        if !(decay > 0.0 && decay < 1.0) {
            return Err(Error::invalid("vpin.decay", "must lie strictly in (0, 1)"));
        }
        Ok(Self {
            bucket_volume,
            ewma_toxicity: 0.0,
            decay,
        })
    }

    /// Current EWMA `VPIN` toxicity estimate in `[0, 1]`.
    #[must_use]
    pub const fn current(&self) -> f64 {
        self.ewma_toxicity
    }

    /// Updates toxicity from a sealed volume bucket with `(buy_volume, sell_volume)`.
    pub fn on_bucket(&mut self, buy_volume: f64, sell_volume: f64) -> f64 {
        let imbalance = ((buy_volume - sell_volume).abs() / self.bucket_volume).clamp(0.0, 1.0);
        self.ewma_toxicity = self.decay * imbalance + (1.0 - self.decay) * self.ewma_toxicity;
        self.ewma_toxicity
    }
}

/// Maximum-Likelihood calibrated univariate exponential Hawkes process parameters (`U4`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct HawkesMleFit {
    /// Baseline exogenous arrival rate $\hat{\mu} > 0$ (events / sec).
    pub mu: f64,
    /// Self-excitation jump amplitude $\hat{\alpha} \ge 0$.
    pub alpha: f64,
    /// Exponential memory decay rate $\hat{\beta} > \hat{\alpha}$.
    pub beta: f64,
    /// Stationary branching ratio $\hat{\eta} = \hat{\alpha} / \hat{\beta} \in [0, 1)$.
    pub branching_ratio: f64,
    /// Maximized exact point-process log-likelihood $\ell(\hat{\mu}, \hat{\alpha}, \hat{\beta})$.
    pub log_likelihood: f64,
}

impl HawkesMleFit {
    /// Instantiates a live streaming [`HawkesIntensity`] from these calibrated MLE parameters.
    ///
    /// # Errors
    ///
    /// Propagates [`HawkesIntensity::new`] validation errors.
    pub fn into_tracker(self) -> Result<HawkesIntensity> {
        HawkesIntensity::new(self.mu, self.alpha, self.beta)
    }
}

/// Evaluates Ozaki (1979) exact $O(N)$ exponential Hawkes log-likelihood and analytical gradient
/// $(\partial \ell / \partial \mu, \partial \ell / \partial \alpha, \partial \ell / \partial \beta)$
/// over sorted arrival offsets `times_sec` ($0 = t_0 \le t_1 \le \dots \le t_{n-1} = T$).
fn hawkes_loglik_and_grad(times_sec: &[f64], mu: f64, alpha: f64, beta: f64) -> (f64, [f64; 3]) {
    let n = times_sec.len();
    let horizon_t = times_sec[n - 1].max(1e-9);
    let mut a_rec = 0.0_f64;
    let mut da_dbeta = 0.0_f64;

    let mut ll_sum = 0.0_f64;
    let mut d_mu = -horizon_t;
    let mut d_alpha = 0.0_f64;
    let mut d_beta = 0.0_f64;
    let mut comp_sum = 0.0_f64;
    let mut dcomp_dbeta = 0.0_f64;

    for i in 0..n {
        if i > 0 {
            let dt = (times_sec[i] - times_sec[i - 1]).max(0.0);
            let decay = libm::exp(-beta * dt);
            da_dbeta = decay * (da_dbeta - dt * (1.0 + a_rec));
            a_rec = decay * (1.0 + a_rec);
        }
        let lam = (mu + alpha * a_rec).max(1e-15);
        ll_sum += libm::log(lam);
        let inv_lam = 1.0 / lam;
        d_mu += inv_lam;
        d_alpha += a_rec * inv_lam;
        d_beta += alpha * da_dbeta * inv_lam;

        let rem = (horizon_t - times_sec[i]).max(0.0);
        let e_rem = libm::exp(-beta * rem);
        comp_sum += 1.0 - e_rem;
        dcomp_dbeta += rem * e_rem;
    }

    let inv_beta = 1.0 / beta;
    let ll = ll_sum - mu * horizon_t - (alpha * inv_beta) * comp_sum;
    d_alpha -= inv_beta * comp_sum;
    d_beta -= alpha * ((dcomp_dbeta * beta - comp_sum) * inv_beta * inv_beta);

    (ll, [d_mu, d_alpha, d_beta])
}

/// Fits a stationary univariate exponential Hawkes process $(\hat{\mu}, \hat{\alpha}, \hat{\beta})$
/// via exact $O(N)$ Ozaki Maximum-Likelihood Estimation over chronological `timestamps_ns` (`U4`).
///
/// Uses an unconstrained stationary parameterization $\mu = e^{u_0}$, $\beta = e^{u_2}$,
/// $\eta = \alpha / \beta = 0.995 \cdot \sigma(u_1) \in (0, 0.995)$ across multiple decay scales
/// with backtracking Armijo gradient ascent so $\hat{\alpha} < \hat{\beta}$ holds identically.
///
/// # Errors
///
/// Returns [`Error::Validation`] if fewer than 8 timestamps are supplied, timestamps are unsorted,
/// or total observation span is zero.
pub fn fit_hawkes_mle(timestamps_ns: &[UnixNanos]) -> Result<HawkesMleFit> {
    if timestamps_ns.len() < 8 {
        return Err(Error::invalid(
            "hawkes_mle.len",
            "requires at least 8 arrival timestamps",
        ));
    }
    for w in timestamps_ns.windows(2) {
        if w[1] < w[0] {
            return Err(Error::invalid(
                "hawkes_mle.order",
                "arrival timestamps must be monotonically non-decreasing",
            ));
        }
    }
    let t0 = timestamps_ns[0];
    let total_span_sec =
        (timestamps_ns[timestamps_ns.len() - 1].saturating_duration_since(t0) as f64) * 1e-9;
    if total_span_sec <= 1e-12 {
        return Err(Error::invalid(
            "hawkes_mle.span",
            "total observation span must be > 0",
        ));
    }

    let times_sec: Vec<f64> = timestamps_ns
        .iter()
        .map(|ts| (ts.saturating_duration_since(t0) as f64) * 1e-9)
        .collect();
    let mean_rate = (times_sec.len() as f64) / total_span_sec;

    let decode_params = |u: [f64; 3]| -> (f64, f64, f64, f64) {
        let mu = libm::exp(u[0].clamp(-20.0, 20.0));
        let sig = 1.0 / (1.0 + libm::exp(-u[1].clamp(-15.0, 15.0)));
        let eta = 0.995 * sig;
        let beta = libm::exp(u[2].clamp(-15.0, 20.0));
        let alpha = eta * beta;
        (mu, alpha, beta, sig)
    };

    let mut best_fit = HawkesMleFit {
        mu: mean_rate * 0.7,
        alpha: mean_rate * 0.3,
        beta: mean_rate * 1.5,
        branching_ratio: 0.2,
        log_likelihood: f64::NEG_INFINITY,
    };

    // Multi-start over slow, medium, and fast burst decay scales relative to mean inter-arrival rate
    for beta_mult in [0.5_f64, 2.0, 8.0, 25.0] {
        let mut u = [
            libm::log((mean_rate * 0.55).max(1e-9)),
            -0.4, // initial branching ratio ~ 0.40
            libm::log((mean_rate * beta_mult).max(1e-6)),
        ];
        let mut step = 0.25_f64;

        for _iter in 0..90 {
            let (mu, alpha, beta, sig) = decode_params(u);
            let (ll, g) = hawkes_loglik_and_grad(&times_sec, mu, alpha, beta);

            // Chain-rule gradient wrt unconstrained u = [ln(mu), logit(eta/0.995), ln(beta)]
            let eta = 0.995 * sig;
            let deta_du1 = 0.995 * sig * (1.0 - sig);
            let gu = [
                g[0] * mu,
                g[1] * beta * deta_du1,
                (g[1] * eta + g[2]) * beta,
            ];
            let gnorm = libm::sqrt(gu[0] * gu[0] + gu[1] * gu[1] + gu[2] * gu[2]);
            if gnorm < 1e-6 {
                break;
            }
            let dir = [gu[0] / gnorm, gu[1] / gnorm, gu[2] / gnorm];

            let mut improved = false;
            let mut trial_step = step;
            for _bt in 0..10 {
                let cand_u = [
                    (u[0] + trial_step * dir[0]).clamp(-20.0, 20.0),
                    (u[1] + trial_step * dir[1]).clamp(-15.0, 15.0),
                    (u[2] + trial_step * dir[2]).clamp(-15.0, 20.0),
                ];
                let (cm, ca, cb, _) = decode_params(cand_u);
                let (cand_ll, _) = hawkes_loglik_and_grad(&times_sec, cm, ca, cb);
                if cand_ll > ll + 1e-4 * trial_step * gnorm {
                    u = cand_u;
                    step = (trial_step * 1.2).min(1.0);
                    improved = true;
                    break;
                }
                trial_step *= 0.5;
            }
            if !improved {
                break;
            }
        }

        let (mu, alpha, beta, _) = decode_params(u);
        let (ll, _) = hawkes_loglik_and_grad(&times_sec, mu, alpha, beta);
        if ll > best_fit.log_likelihood {
            best_fit = HawkesMleFit {
                mu,
                alpha,
                beta,
                branching_ratio: alpha / beta,
                log_likelihood: ll,
            };
        }
    }

    Ok(best_fit)
}

#[cfg(test)]
mod hawkes_mle_tests {
    use stratyx_core::{Result, UnixNanos};

    use crate::microstructure::fit_hawkes_mle;

    #[test]
    fn hawkes_mle_detects_self_exciting_burst_clustering_over_poisson() -> Result<()> {
        // Construct clustered arrival bursts (every main arrival triggers a rapid 3-event micro-burst
        // at +5ms, +12ms, +25ms before a 1.0s quiet gap) -> true branching ratio strongly > 0.35!
        let mut arrivals = Vec::new();
        for cluster in 0..30_u64 {
            let base_ns = cluster * 1_000_000_000;
            arrivals.push(UnixNanos(base_ns));
            arrivals.push(UnixNanos(base_ns + 5_000_000));
            arrivals.push(UnixNanos(base_ns + 12_000_000));
            arrivals.push(UnixNanos(base_ns + 25_000_000));
        }
        let fit = fit_hawkes_mle(&arrivals)?;
        assert!(fit.mu > 0.0 && fit.alpha > 0.0 && fit.beta > fit.alpha);
        assert!(fit.branching_ratio > 0.40 && fit.branching_ratio < 0.995);
        let _tracker = fit.into_tracker()?;
        Ok(())
    }
}
