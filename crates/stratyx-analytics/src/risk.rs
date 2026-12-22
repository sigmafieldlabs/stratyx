//! Institutional portfolio return, downside-risk, tail-VaR/CVaR, Cornish–Fisher quantile,
//! underwater drawdown, and rolling Sharpe analytics (`U4`).

use serde::{Deserialize, Serialize};
use stratyx_core::{Error, Result};

/// Comprehensive institutional risk and tail-loss analytics computed from a period return series (`U4`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PortfolioRiskMetrics {
    /// Compounded annualized geometric return (`CAGR`).
    pub annualized_return: f64,
    /// Annualized return volatility.
    pub annualized_volatility: f64,
    /// Annualized Sharpe Ratio above `risk_free_per_period`.
    pub sharpe_ratio: f64,
    /// Annualized Sortino Ratio penalizing only downside semi-deviation below `risk_free_per_period`.
    pub sortino_ratio: f64,
    /// Calmar Ratio (`annualized_return / max_drawdown_fraction`).
    pub calmar_ratio: f64,
    /// Keating & Shadwick Omega Ratio ($\sum \max(0, r_t - \tau) / \sum \max(0, \tau - r_t)$).
    pub omega_ratio: f64,
    /// Tail Ratio (`|95th percentile return| / |5th percentile return|`).
    pub tail_ratio: f64,
    /// Gross profit divided by gross loss (`sum(r > 0) / |sum(r < 0)|`).
    pub profit_factor: f64,
    /// Fraction of positive-return periods (`[0, 1]`).
    pub win_rate: f64,
    /// Sample third standardized moment (skewness).
    pub skewness: f64,
    /// Sample fourth standardized excess moment ($\text{kurtosis} - 3$).
    pub excess_kurtosis: f64,
    /// Non-parametric 95% Historical Value-at-Risk (positive loss fraction).
    pub historical_var_95: f64,
    /// Non-parametric 95% Expected Shortfall / Conditional VaR (positive loss fraction).
    pub historical_cvar_95: f64,
    /// Non-parametric 99% Historical Value-at-Risk (positive loss fraction).
    pub historical_var_99: f64,
    /// Non-parametric 99% Expected Shortfall / Conditional VaR (positive loss fraction).
    pub historical_cvar_99: f64,
    /// Four-moment Cornish–Fisher 99% Value-at-Risk capturing negative skew & kurtosis fat tails.
    pub cornish_fisher_var_99: f64,
    /// Maximum peak-to-trough percentage drawdown (`[0, 100]`).
    pub max_drawdown_pct: f64,
    /// Underwater percentage drawdown trajectory (`<= 0.0` at every point, length `returns.len() + 1`).
    pub underwater_drawdown_pct: Vec<f64>,
}

impl PortfolioRiskMetrics {
    /// Computes [`PortfolioRiskMetrics`] from arithmetic `returns` sampled at `periods_per_year`
    /// (`252.0` daily, `365.0` crypto, `252.0 * 6.5` hourly) relative to `risk_free_per_period`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `returns.len() < 3`, `periods_per_year <= 0`, or non-finite
    /// values appear.
    pub fn from_returns(
        returns: &[f64],
        periods_per_year: f64,
        risk_free_per_period: f64,
    ) -> Result<Self> {
        let n = returns.len();
        if n < 3 || !(periods_per_year > 0.0 && periods_per_year.is_finite()) {
            return Err(Error::invalid(
                "risk_metrics.inputs",
                "requires at least 3 return observations and periods_per_year > 0",
            ));
        }
        if returns.iter().any(|r| !r.is_finite()) || !risk_free_per_period.is_finite() {
            return Err(Error::invalid(
                "risk_metrics.finite",
                "returns and risk_free_per_period must be finite",
            ));
        }

        let nf = n as f64;
        let mean_r = returns.iter().sum::<f64>() / nf;
        let excess_mean = mean_r - risk_free_per_period;

        let mut m2 = 0.0_f64;
        let mut m3 = 0.0_f64;
        let mut m4 = 0.0_f64;
        let mut downside_sq = 0.0_f64;
        let mut gains = 0.0_f64;
        let mut losses = 0.0_f64;
        let mut gross_pos = 0.0_f64;
        let mut gross_neg = 0.0_f64;
        let mut wins = 0_usize;

        let mut eq = 1.0_f64;
        let mut peak = 1.0_f64;
        let mut max_dd_frac = 0.0_f64;
        let mut underwater = Vec::with_capacity(n + 1);
        underwater.push(0.0);

        for &r in returns {
            let d = r - mean_r;
            let d2 = d * d;
            m2 += d2;
            m3 += d2 * d;
            m4 += d2 * d2;

            let ex = r - risk_free_per_period;
            if ex >= 0.0 {
                gains += ex;
            } else {
                losses -= ex;
                downside_sq += ex * ex;
            }
            if r > 0.0 {
                wins += 1;
                gross_pos += r;
            } else if r < 0.0 {
                gross_neg -= r;
            }

            eq = (eq * (1.0 + r)).max(1e-12);
            peak = peak.max(eq);
            let dd_frac = (peak - eq) / peak;
            max_dd_frac = max_dd_frac.max(dd_frac);
            underwater.push(-dd_frac * 100.0);
        }

        let var_sample = m2 / ((n - 1) as f64);
        let std_r = libm::sqrt(var_sample.max(0.0));
        let ann_sqrt = libm::sqrt(periods_per_year);
        let annualized_volatility = std_r * ann_sqrt;
        let annualized_return = libm::pow(eq, periods_per_year / nf) - 1.0;

        let sharpe_ratio = if std_r > 1e-15 {
            (excess_mean / std_r) * ann_sqrt
        } else {
            0.0
        };
        let downside_std = libm::sqrt(downside_sq / nf);
        let sortino_ratio = if downside_std > 1e-15 {
            (excess_mean / downside_std) * ann_sqrt
        } else if excess_mean > 0.0 {
            99.0
        } else {
            0.0
        };
        let calmar_ratio = if max_dd_frac > 1e-9 {
            annualized_return / max_dd_frac
        } else {
            0.0
        };
        let omega_ratio = if losses > 1e-15 {
            gains / losses
        } else if gains > 0.0 {
            99.0
        } else {
            1.0
        };
        let profit_factor = if gross_neg > 1e-15 {
            gross_pos / gross_neg
        } else if gross_pos > 0.0 {
            99.0
        } else {
            1.0
        };

        let pop_std = libm::sqrt((m2 / nf).max(1e-24));
        let skewness = (m3 / nf) / (pop_std * pop_std * pop_std);
        let excess_kurtosis = (m4 / nf) / (pop_std * pop_std * pop_std * pop_std) - 3.0;

        let mut sorted = returns.to_vec();
        sorted.sort_by(f64::total_cmp);
        let q05 = empirical_quantile(&sorted, 0.05);
        let q01 = empirical_quantile(&sorted, 0.01);
        let q95 = empirical_quantile(&sorted, 0.95);

        let tail_ratio = if q05.abs() > 1e-15 {
            q95.abs() / q05.abs()
        } else {
            1.0
        };

        let historical_var_95 = (-q05).max(0.0);
        let historical_var_99 = (-q01).max(0.0);
        let historical_cvar_95 = expected_shortfall_alpha(&sorted, 0.05).max(historical_var_95);
        let historical_cvar_99 = expected_shortfall_alpha(&sorted, 0.01).max(historical_var_99);

        // Cornish-Fisher 1% left-tail quantile z_cf around z = -2.326347874
        let z = -2.326_347_874_040_840_8_f64;
        let z2 = z * z;
        let z3 = z2 * z;
        let s = skewness;
        let k = excess_kurtosis;
        let z_cf = z + (z2 - 1.0) * s / 6.0 + (z3 - 3.0 * z) * k / 24.0
            - (2.0 * z3 - 5.0 * z) * s * s / 36.0;
        let cornish_fisher_var_99 = (-(mean_r + z_cf * std_r)).max(0.0);

        Ok(Self {
            annualized_return,
            annualized_volatility,
            sharpe_ratio,
            sortino_ratio,
            calmar_ratio,
            omega_ratio,
            tail_ratio,
            profit_factor,
            win_rate: (wins as f64) / nf,
            skewness,
            excess_kurtosis,
            historical_var_95,
            historical_cvar_95,
            historical_var_99,
            historical_cvar_99,
            cornish_fisher_var_99,
            max_drawdown_pct: max_dd_frac * 100.0,
            underwater_drawdown_pct: underwater,
        })
    }
}

/// Computes the underwater percentage drawdown series (`<= 0.0`) directly from an `equity_curve`.
#[must_use]
pub fn underwater_drawdown_from_equity(equity_curve: &[f64]) -> Vec<f64> {
    let mut peak = 0.0_f64;
    let mut out = Vec::with_capacity(equity_curve.len());
    for &eq in equity_curve {
        peak = peak.max(eq);
        if peak > 1e-12 {
            out.push(-((peak - eq).max(0.0) / peak) * 100.0);
        } else {
            out.push(0.0);
        }
    }
    out
}

/// Computes rolling annualized Sharpe Ratios over a sliding `window` (`>= 2`) of `returns`.
#[must_use]
pub fn rolling_sharpe_series(returns: &[f64], window: usize, periods_per_year: f64) -> Vec<f64> {
    if window < 2 || returns.len() < window || periods_per_year <= 0.0 {
        return Vec::new();
    }
    let wf = window as f64;
    let ann = libm::sqrt(periods_per_year);
    let mut out = Vec::with_capacity(returns.len() - window + 1);
    for slice in returns.windows(window) {
        let m = slice.iter().sum::<f64>() / wf;
        let v = slice.iter().map(|r| (r - m) * (r - m)).sum::<f64>() / ((window - 1) as f64);
        let sd = libm::sqrt(v.max(0.0));
        out.push(if sd > 1e-15 { (m / sd) * ann } else { 0.0 });
    }
    out
}

fn empirical_quantile(sorted: &[f64], q: f64) -> f64 {
    let pos =
        (q.clamp(0.0, 1.0) * ((sorted.len() - 1) as f64)).clamp(0.0, (sorted.len() - 1) as f64);
    let lo = libm::floor(pos) as usize;
    let hi = (lo + 1).min(sorted.len() - 1);
    let frac = pos - (lo as f64);
    sorted[lo] * (1.0 - frac) + sorted[hi] * frac
}

fn expected_shortfall_alpha(sorted: &[f64], alpha: f64) -> f64 {
    let tail_mass = (alpha.clamp(1e-6, 1.0) * (sorted.len() as f64)).max(1.0);
    let full = (libm::floor(tail_mass) as usize).min(sorted.len());
    let rem = tail_mass - (full as f64);
    let mut sum: f64 = sorted[..full].iter().sum();
    if rem > 0.0 && full < sorted.len() {
        sum += rem * sorted[full];
    }
    (-(sum / tail_mass)).max(0.0)
}

#[cfg(test)]
mod tests {
    use stratyx_core::Result;

    use crate::risk::{
        PortfolioRiskMetrics, rolling_sharpe_series, underwater_drawdown_from_equity,
    };

    #[test]
    fn portfolio_risk_metrics_compute_sortino_calmar_omega_cvar_and_cornish_fisher() -> Result<()> {
        let mut rets = Vec::with_capacity(120);
        for i in 0..120 {
            if i % 15 == 7 {
                rets.push(-0.022); // occasional left-tail shock
            } else {
                rets.push(0.0035 + ((i % 4) as f64) * 0.0005);
            }
        }
        let m = PortfolioRiskMetrics::from_returns(&rets, 252.0, 0.0)?;
        assert!(m.annualized_return > 0.20);
        assert!(m.sharpe_ratio > 1.5);
        assert!(m.sortino_ratio > 1.5);
        assert!(m.calmar_ratio > 2.0);
        assert!(m.omega_ratio > 1.5);
        assert!(m.profit_factor > 1.5);
        assert!(m.historical_cvar_95 >= m.historical_var_95);
        assert!(m.cornish_fisher_var_99 > 0.015);
        assert_eq!(m.underwater_drawdown_pct.len(), 121);

        let uw = underwater_drawdown_from_equity(&[100.0, 110.0, 99.0, 115.0]);
        assert!((uw[2] - (-10.0)).abs() < 1e-9);
        let roll = rolling_sharpe_series(&rets, 20, 252.0);
        assert_eq!(roll.len(), 101);
        Ok(())
    }
}
