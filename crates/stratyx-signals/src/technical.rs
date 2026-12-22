//! Irregularly spaced continuous-time EWMA, Hayashi–Yoshida (2005) asynchronous cross-asset
//! covariance, streaming RSI/ATR, fractional differentiation, and symmetric CUSUM break filters (`SG02`).

use stratyx_core::{Error, Result, UnixNanos};

/// Continuous-time exponentially weighted moving average updated at irregular tick intervals.
#[derive(Debug, Clone, Copy)]
pub struct IrregularEwma {
    half_life_sec: f64,
    value: Option<f64>,
    last_ts: Option<UnixNanos>,
}

impl IrregularEwma {
    /// Constructs an [`IrregularEwma`] with strictly positive `half_life_sec`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `half_life_sec <= 0` or is non-finite.
    pub fn new(half_life_sec: f64) -> Result<Self> {
        if !(half_life_sec > 0.0 && half_life_sec.is_finite()) {
            return Err(Error::invalid(
                "ewma.half_life_sec",
                "half_life_sec must be finite and > 0",
            ));
        }
        Ok(Self {
            half_life_sec,
            value: None,
            last_ts: None,
        })
    }

    /// Latest filtered estimate.
    #[must_use]
    pub const fn current(&self) -> Option<f64> {
        self.value
    }

    /// Updates the filter with `(ts, sample)` using exact decay $w = \exp(-\ln(2)\,\Delta t / \tau_{1/2})$.
    pub fn update(&mut self, ts: UnixNanos, sample: f64) -> f64 {
        match (self.value, self.last_ts) {
            (Some(prev_val), Some(prev_ts)) => {
                let dt_sec = (ts.saturating_duration_since(prev_ts) as f64) * 1e-9;
                let decay = libm::exp(-core::f64::consts::LN_2 * dt_sec / self.half_life_sec);
                let next = (1.0 - decay) * sample + decay * prev_val;
                self.value = Some(next);
                self.last_ts = Some(ts);
                next
            }
            _ => {
                self.value = Some(sample);
                self.last_ts = Some(ts);
                sample
            }
        }
    }
}

/// Hayashi–Yoshida (2005) unbiased overlap-interval covariance and correlation estimator for two
/// non-synchronously traded assets (`X` and `Y`), eliminating the high-frequency Epps effect.
#[derive(Debug, Clone, Default)]
pub struct HayashiYoshidaCovariance {
    x_obs: Vec<(UnixNanos, f64)>,
    y_obs: Vec<(UnixNanos, f64)>,
}

impl HayashiYoshidaCovariance {
    /// Creates an empty [`HayashiYoshidaCovariance`] accumulator.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            x_obs: Vec::new(),
            y_obs: Vec::new(),
        }
    }

    /// Records a tick or log-price observation on asset `X`.
    pub fn push_x(&mut self, ts: UnixNanos, log_price: f64) {
        self.x_obs.push((ts, log_price));
    }

    /// Records a tick or log-price observation on asset `Y`.
    pub fn push_y(&mut self, ts: UnixNanos, log_price: f64) {
        self.y_obs.push((ts, log_price));
    }

    /// Computes `(realized_var_x, realized_var_y, hy_covariance, hy_correlation)` across all
    /// overlapping tick intervals $(t_{i-1}^X, t_i^X] \cap (t_{j-1}^Y, t_j^Y] \neq \emptyset$.
    #[must_use]
    pub fn compute(&self) -> (f64, f64, f64, f64) {
        if self.x_obs.len() < 2 || self.y_obs.len() < 2 {
            return (0.0, 0.0, 0.0, 0.0);
        }
        let mut vx = 0.0_f64;
        for idx in 1..self.x_obs.len() {
            let dx = self.x_obs[idx].1 - self.x_obs[idx - 1].1;
            vx += dx * dx;
        }
        let mut vy = 0.0_f64;
        for jdx in 1..self.y_obs.len() {
            let dy = self.y_obs[jdx].1 - self.y_obs[jdx - 1].1;
            vy += dy * dy;
        }

        let mut cov = 0.0_f64;
        let mut j_start = 1_usize;
        for i in 1..self.x_obs.len() {
            let x_t0 = self.x_obs[i - 1].0;
            let x_t1 = self.x_obs[i].0;
            if x_t1 <= x_t0 {
                continue;
            }
            let dx = self.x_obs[i].1 - self.x_obs[i - 1].1;

            while j_start < self.y_obs.len() && self.y_obs[j_start].0 <= x_t0 {
                j_start += 1;
            }
            let mut j = j_start;
            while j < self.y_obs.len() && self.y_obs[j - 1].0 < x_t1 {
                let y_t0 = self.y_obs[j - 1].0;
                let y_t1 = self.y_obs[j].0;
                if y_t1 > y_t0 && x_t0 < y_t1 && y_t0 < x_t1 {
                    let dy = self.y_obs[j].1 - self.y_obs[j - 1].1;
                    cov += dx * dy;
                }
                j += 1;
            }
        }

        let denom = libm::sqrt(vx * vy);
        let corr = if denom <= 1e-18 {
            0.0
        } else {
            (cov / denom).clamp(-1.0, 1.0)
        };
        (vx, vy, cov, corr)
    }
}

/// Allocation-free Wilder $O(1)$ Relative Strength Index (`RSI`) in `[0.0, 100.0]`.
#[derive(Debug, Clone, Copy)]
pub struct StreamingRsi {
    alpha: f64,
    prev_close: Option<f64>,
    avg_gain: f64,
    avg_loss: f64,
    initialized_gains: bool,
}

impl StreamingRsi {
    /// Constructs a [`StreamingRsi`] with Wilder smoothing period `period >= 2`.
    #[must_use]
    pub fn new(period: usize) -> Self {
        let p = period.max(2) as f64;
        Self {
            alpha: 1.0 / p,
            prev_close: None,
            avg_gain: 0.0,
            avg_loss: 0.0,
            initialized_gains: false,
        }
    }

    /// Updates RSI with `close` and returns the current index in `[0.0, 100.0]`.
    pub fn update(&mut self, close: f64) -> f64 {
        let Some(prev) = self.prev_close.replace(close) else {
            return 50.0;
        };
        let diff = close - prev;
        let gain = diff.max(0.0);
        let loss = (-diff).max(0.0);
        if !self.initialized_gains {
            self.avg_gain = gain;
            self.avg_loss = loss;
            self.initialized_gains = true;
        } else {
            self.avg_gain = self.alpha * gain + (1.0 - self.alpha) * self.avg_gain;
            self.avg_loss = self.alpha * loss + (1.0 - self.alpha) * self.avg_loss;
        }
        let denom = self.avg_gain + self.avg_loss;
        if denom <= 1e-18 {
            50.0
        } else {
            100.0 * (self.avg_gain / denom)
        }
    }
}

/// Allocation-free Wilder $O(1)$ Average True Range (`ATR`).
#[derive(Debug, Clone, Copy)]
pub struct StreamingAtr {
    alpha: f64,
    prev_close: Option<f64>,
    atr: f64,
}

impl StreamingAtr {
    /// Constructs a [`StreamingAtr`] with Wilder period `period >= 1`.
    #[must_use]
    pub fn new(period: usize) -> Self {
        Self {
            alpha: 1.0 / (period.max(1) as f64),
            prev_close: None,
            atr: 0.0,
        }
    }

    /// Updates ATR from bar `(high, low, close)` and returns current `ATR`.
    pub fn update(&mut self, high: f64, low: f64, close: f64) -> f64 {
        let tr = match self.prev_close.replace(close) {
            None => (high - low).max(0.0),
            Some(pc) => (high - low).max((high - pc).abs()).max((low - pc).abs()),
        };
        if self.atr == 0.0 {
            self.atr = tr;
        } else {
            self.atr = self.alpha * tr + (1.0 - self.alpha) * self.atr;
        }
        self.atr
    }
}

/// López de Prado (2018) Symmetric `CUSUM` structural-break event filter.
///
/// Emits `+1` on upward cumulative excursion $\ge h$, `-1` on downward excursion $\le -h$, and `0`
/// otherwise, resetting the triggered side accumulator to `0.0`.
#[derive(Debug, Clone, Copy)]
pub struct CusumFilter {
    threshold: f64,
    s_pos: f64,
    s_neg: f64,
    prev_val: Option<f64>,
}

impl CusumFilter {
    /// Constructs a [`CusumFilter`] with strictly positive excursion `threshold`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `threshold <= 0`.
    pub fn new(threshold: f64) -> Result<Self> {
        if !(threshold > 0.0 && threshold.is_finite()) {
            return Err(Error::invalid("cusum.threshold", "must be finite and > 0"));
        }
        Ok(Self {
            threshold,
            s_pos: 0.0,
            s_neg: 0.0,
            prev_val: None,
        })
    }

    /// Steps the filter with `sample`, returning `+1` (upside break), `-1` (downside break), or `0`.
    pub fn update(&mut self, sample: f64) -> i8 {
        let Some(prev) = self.prev_val.replace(sample) else {
            return 0;
        };
        let dy = sample - prev;
        self.s_pos = (self.s_pos + dy).max(0.0);
        self.s_neg = (self.s_neg + dy).min(0.0);
        if self.s_pos >= self.threshold {
            self.s_pos = 0.0;
            1
        } else if self.s_neg <= -self.threshold {
            self.s_neg = 0.0;
            -1
        } else {
            0
        }
    }
}

/// Computes fixed-window fractional-differentiation weights $(1 - B)^d$ truncated at `weight_floor`.
///
/// # Errors
///
/// Returns [`Error::Validation`] if `d` is outside `(0.0, 2.0)` or `max_lags == 0`.
pub fn fractional_diff_weights(d: f64, weight_floor: f64, max_lags: usize) -> Result<Vec<f64>> {
    if !(d > 0.0 && d < 2.0) {
        return Err(Error::invalid("frac_diff.d", "d must lie in (0.0, 2.0)"));
    }
    if max_lags == 0 {
        return Err(Error::invalid(
            "frac_diff.max_lags",
            "max_lags must be >= 1",
        ));
    }
    let mut weights = Vec::with_capacity(max_lags);
    let mut w = 1.0_f64;
    weights.push(w);
    for k in 1..max_lags {
        let kf = k as f64;
        w = -w * (d - kf + 1.0) / kf;
        if w.abs() < weight_floor {
            break;
        }
        weights.push(w);
    }
    Ok(weights)
}
