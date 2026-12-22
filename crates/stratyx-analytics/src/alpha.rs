//! Cross-sectional Pearson `IC` & Spearman `RankIC`, alpha decay half-life, Purged & Embargoed
//! K-Fold CV, `PSR`, `DSR`, Combinatorially Symmetric Cross-Validation (`CSCV / PBO`), capacity,
//! and dynamic capital sizing (`AN02`).

use serde::{Deserialize, Serialize};
use stratyx_core::{Error, Result};

fn standard_normal_cdf(z: f64) -> f64 {
    0.5 * (1.0 + libm::erf(z / core::f64::consts::SQRT_2))
}

fn standard_normal_inv_cdf(p: f64) -> f64 {
    let clamped = p.clamp(1e-12, 1.0 - 1e-12);
    const A: [f64; 6] = [
        -3.969_683_028_665_376e1,
        2.209_460_984_245_205e2,
        -2.759_285_104_469_687e2,
        1.383_577_518_672_69e2,
        -3.066_479_806_614_716e1,
        2.506_628_277_459_239,
    ];
    const B: [f64; 5] = [
        -5.447_609_879_822_406e1,
        1.615_858_368_580_409e2,
        -1.556_989_798_598_866e2,
        6.680_131_188_771_972e1,
        -1.328_068_155_288_572e1,
    ];
    const C: [f64; 6] = [
        -7.784_894_002_430_293e-3,
        -3.223_964_580_411_365e-1,
        -2.400_758_277_161_838,
        -2.549_732_539_343_734,
        4.374_664_141_464_968,
        2.938_163_982_698_783,
    ];
    const D: [f64; 4] = [
        7.784_695_709_041_462e-3,
        3.224_671_290_700_398e-1,
        2.445_134_137_142_996,
        3.754_408_661_907_416,
    ];

    let p_low = 0.02425;
    let p_high = 1.0 - p_low;
    if clamped < p_low {
        let q = libm::sqrt(-2.0 * libm::log(clamped));
        (((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5])
            / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0)
    } else if clamped <= p_high {
        let q = clamped - 0.5;
        let r = q * q;
        (((((A[0] * r + A[1]) * r + A[2]) * r + A[3]) * r + A[4]) * r + A[5]) * q
            / (((((B[0] * r + B[1]) * r + B[2]) * r + B[3]) * r + B[4]) * r + 1.0)
    } else {
        let q = libm::sqrt(-2.0 * libm::log(1.0 - clamped));
        -(((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5])
            / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0)
    }
}

/// Cross-sectional Pearson Information Coefficient (`IC`) between `signals` and `forward_returns`.
///
/// # Errors
///
/// Returns [`Error::Validation`] if slices have fewer than 2 observations or mismatched lengths.
pub fn pearson_ic(signals: &[f64], forward_returns: &[f64]) -> Result<f64> {
    if signals.len() < 2 || signals.len() != forward_returns.len() {
        return Err(Error::invalid(
            "alpha.pearson_ic",
            "signals and forward_returns must share length >= 2",
        ));
    }
    let n = signals.len() as f64;
    let mean_x = signals.iter().sum::<f64>() / n;
    let mean_y = forward_returns.iter().sum::<f64>() / n;
    let mut cov = 0.0_f64;
    let mut vx = 0.0_f64;
    let mut vy = 0.0_f64;
    for (&x, &y) in signals.iter().zip(forward_returns.iter()) {
        let dx = x - mean_x;
        let dy = y - mean_y;
        cov += dx * dy;
        vx += dx * dx;
        vy += dy * dy;
    }
    let denom = libm::sqrt(vx * vy);
    if denom <= 1e-18 {
        Ok(0.0)
    } else {
        Ok((cov / denom).clamp(-1.0, 1.0))
    }
}

fn fractional_ranks(values: &[f64]) -> Vec<f64> {
    let n = values.len();
    let mut idx: Vec<usize> = (0..n).collect();
    idx.sort_by(|&a, &b| values[a].total_cmp(&values[b]));
    let mut ranks = vec![0.0_f64; n];
    let mut start = 0;
    while start < n {
        let mut end = start + 1;
        while end < n && (values[idx[end]] - values[idx[start]]).abs() <= 1e-15 {
            end += 1;
        }
        let avg_rank = 0.5 * ((start + 1 + end) as f64);
        for &orig in &idx[start..end] {
            ranks[orig] = avg_rank;
        }
        start = end;
    }
    ranks
}

/// Cross-sectional Spearman Rank Information Coefficient (`RankIC`, robust to fat-tailed outliers).
///
/// # Errors
///
/// Returns [`Error::Validation`] if slices have fewer than 2 observations or mismatched lengths.
pub fn spearman_rank_ic(signals: &[f64], forward_returns: &[f64]) -> Result<f64> {
    if signals.len() < 2 || signals.len() != forward_returns.len() {
        return Err(Error::invalid(
            "alpha.rank_ic",
            "signals and forward_returns must share length >= 2",
        ));
    }
    let rx = fractional_ranks(signals);
    let ry = fractional_ranks(forward_returns);
    pearson_ic(&rx, &ry)
}

/// Estimates exponential alpha-decay half-life $t_{1/2}$ from `(horizon, ic_value)` pairs where
/// $\text{IC}(h) \approx \text{IC}_0 e^{-\kappa h}$.
#[must_use]
pub fn alpha_decay_half_life(horizons: &[f64], ic_values: &[f64]) -> Option<f64> {
    if horizons.len() < 2 || horizons.len() != ic_values.len() {
        return None;
    }
    let mut pairs = Vec::new();
    for (&h, &ic) in horizons.iter().zip(ic_values.iter()) {
        if h >= 0.0 && ic > 1e-6 {
            pairs.push((h, libm::log(ic)));
        }
    }
    if pairs.len() < 2 {
        return None;
    }
    let n = pairs.len() as f64;
    let mx = pairs.iter().map(|p| p.0).sum::<f64>() / n;
    let my = pairs.iter().map(|p| p.1).sum::<f64>() / n;
    let mut num = 0.0_f64;
    let mut den = 0.0_f64;
    for (x, y) in pairs {
        num += (x - mx) * (y - my);
        den += (x - mx) * (x - mx);
    }
    if den <= 1e-18 {
        return None;
    }
    let slope = num / den;
    if slope >= -1e-12 {
        None
    } else {
        Some(core::f64::consts::LN_2 / (-slope))
    }
}

/// Train/test index partition produced by [`purged_embargoed_kfold_splits`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PurgedFoldSplit {
    /// Leak-free training sample indices (purged of label overlaps and post-test embargoed).
    pub train_indices: Vec<usize>,
    /// Contiguous out-of-sample test fold indices.
    pub test_indices: Vec<usize>,
}

/// Generates López de Prado (2018) Purged & Embargoed K-Fold cross-validation splits for `n_samples`
/// observations whose forward return labels span `label_horizon_bars` bars, adding an post-test
/// `embargo_bars` buffer to prevent serial-correlation leakage.
///
/// # Errors
///
/// Returns [`Error::Validation`] if `k_folds < 2` or `n_samples < k_folds * 2`.
pub fn purged_embargoed_kfold_splits(
    n_samples: usize,
    k_folds: usize,
    label_horizon_bars: usize,
    embargo_bars: usize,
) -> Result<Vec<PurgedFoldSplit>> {
    if k_folds < 2 || n_samples < k_folds * 2 {
        return Err(Error::invalid(
            "purged_cv.inputs",
            "requires k_folds >= 2 and n_samples >= 2 * k_folds",
        ));
    }
    let fold_size = n_samples / k_folds;
    let mut splits = Vec::with_capacity(k_folds);

    for fold in 0..k_folds {
        let test_start = fold * fold_size;
        let test_end = if fold + 1 == k_folds {
            n_samples
        } else {
            (fold + 1) * fold_size
        };
        let test_indices: Vec<usize> = (test_start..test_end).collect();

        // Any training sample `i` whose label interval `[i, i + label_horizon_bars]` overlaps
        // `[test_start, test_end)` OR falls in `[test_end, test_end + embargo_bars)` is purged!
        let purge_left = test_start.saturating_sub(label_horizon_bars);
        let embargo_right = (test_end + embargo_bars).min(n_samples);

        let train_indices: Vec<usize> = (0..n_samples)
            .filter(|&i| i < purge_left || i >= embargo_right)
            .collect();

        splits.push(PurgedFoldSplit {
            train_indices,
            test_indices,
        });
    }
    Ok(splits)
}

/// Bailey & López de Prado (2012) Probabilistic Sharpe Ratio (`PSR`).
///
/// # Errors
///
/// Returns [`Error::Validation`] if `n_obs < 3` or non-normality variance factor is non-positive.
pub fn probabilistic_sharpe_ratio(
    observed_sr: f64,
    benchmark_sr: f64,
    n_obs: usize,
    skew: f64,
    kurtosis: f64,
) -> Result<f64> {
    if n_obs < 3 {
        return Err(Error::invalid("alpha.psr", "n_obs must be >= 3"));
    }
    let var_factor = 1.0 - skew * observed_sr + 0.25 * (kurtosis - 1.0) * observed_sr * observed_sr;
    if !(var_factor > 0.0 && var_factor.is_finite()) {
        return Err(Error::invalid(
            "alpha.psr",
            "implied Sharpe estimator variance must be finite and > 0",
        ));
    }
    let z = (observed_sr - benchmark_sr) * libm::sqrt((n_obs - 1) as f64 / var_factor);
    Ok(standard_normal_cdf(z))
}

/// Bailey & López de Prado (2014) Deflated Sharpe Ratio (`DSR`) correcting for multiple-testing
/// selection bias across `n_trials` backtested configurations.
///
/// # Errors
///
/// Returns [`Error::Validation`] if `n_trials == 0`, `trials_sr_std < 0`, or `n_obs < 3`.
pub fn deflated_sharpe_ratio(
    observed_sr: f64,
    n_obs: usize,
    skew: f64,
    kurtosis: f64,
    n_trials: usize,
    trials_sr_std: f64,
) -> Result<f64> {
    if n_trials == 0 || trials_sr_std < 0.0 {
        return Err(Error::invalid(
            "alpha.dsr",
            "n_trials must be >= 1 and trials_sr_std >= 0",
        ));
    }
    let sr_star = if n_trials == 1 || trials_sr_std == 0.0 {
        0.0
    } else {
        const EULER_GAMMA: f64 = 0.577_215_664_901_532_9;
        let n = n_trials as f64;
        let z1 = standard_normal_inv_cdf(1.0 - 1.0 / n);
        let z2 = standard_normal_inv_cdf(1.0 - 1.0 / (n * core::f64::consts::E));
        trials_sr_std * ((1.0 - EULER_GAMMA) * z1 + EULER_GAMMA * z2)
    };
    probabilistic_sharpe_ratio(observed_sr, sr_star, n_obs, skew, kurtosis)
}

/// Output of Bailey, Borwein, López de Prado & Zhu (2017) Combinatorially Symmetric
/// Cross-Validation (`CSCV`) Probability of Backtest Overfitting (`PBO`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CscvPboResult {
    /// Probability of Backtest Overfitting $\text{PBO} = P(\lambda < 0) \in [0, 1]$.
    pub pbo: f64,
    /// Mean out-of-sample relative rank $\bar{\omega} \in (0, 1)$ of in-sample optimal trials.
    pub mean_oos_relative_rank: f64,
    /// Mean logit $\lambda = \ln(\bar{\omega} / (1 - \bar{\omega}))$.
    pub mean_logit: f64,
    /// Number of combinatorially symmetric train/test partitions evaluated $\binom{S}{S/2}$.
    pub combinations_evaluated: usize,
}

/// Evaluates exact Combinatorially Symmetric Cross-Validation (`CSCV / PBO`) over a row-major
/// `n_periods × n_trials` `trial_returns` matrix partitioned into `n_slices` (`even, 4..=12`).
///
/// # Errors
///
/// Returns [`Error::Validation`] if `n_trials < 2`, `n_slices` is odd or outside `4..=12`, or
/// `n_periods < n_slices * 2`.
pub fn cscv_probability_of_backtest_overfitting(
    n_periods: usize,
    n_trials: usize,
    trial_returns: &[f64],
    n_slices: usize,
) -> Result<CscvPboResult> {
    if n_trials < 2
        || !(4..=12).contains(&n_slices)
        || !n_slices.is_multiple_of(2)
        || n_periods < n_slices * 2
    {
        return Err(Error::invalid(
            "cscv.inputs",
            "requires n_trials >= 2, even n_slices in 4..=12, and n_periods >= 2 * n_slices",
        ));
    }
    if trial_returns.len() != n_periods * n_trials {
        return Err(Error::invalid(
            "cscv.matrix",
            "trial_returns length must equal n_periods * n_trials",
        ));
    }

    let half = n_slices / 2;
    let slice_len = n_periods / n_slices;

    // Pre-aggregate per-slice sum and sum-of-squares per trial so each combination evaluates in O(S * M)!
    let mut slice_sum = vec![0.0_f64; n_slices * n_trials];
    let mut slice_sq = vec![0.0_f64; n_slices * n_trials];
    let mut slice_cnt = vec![0_usize; n_slices];

    for s in 0..n_slices {
        let t0 = s * slice_len;
        let t1 = if s + 1 == n_slices {
            n_periods
        } else {
            (s + 1) * slice_len
        };
        slice_cnt[s] = t1 - t0;
        for t in t0..t1 {
            let row = t * n_trials;
            for m in 0..n_trials {
                let r = trial_returns[row + m];
                slice_sum[s * n_trials + m] += r;
                slice_sq[s * n_trials + m] += r * r;
            }
        }
    }

    let total_masks = 1_usize << n_slices;
    let mut overfit_count = 0_usize;
    let mut total_combos = 0_usize;
    let mut rank_sum = 0.0_f64;
    let mut logit_sum = 0.0_f64;

    for mask in 0..total_masks {
        if (mask.count_ones() as usize) != half {
            continue;
        }
        total_combos += 1;

        let mut best_is_trial = 0_usize;
        let mut best_is_sr = f64::NEG_INFINITY;
        let mut oos_srs = vec![0.0_f64; n_trials];

        for m in 0..n_trials {
            let mut is_sum = 0.0_f64;
            let mut is_sq = 0.0_f64;
            let mut is_n = 0_usize;
            let mut oos_sum = 0.0_f64;
            let mut oos_sq = 0.0_f64;
            let mut oos_n = 0_usize;

            for s in 0..n_slices {
                let sm = slice_sum[s * n_trials + m];
                let sq = slice_sq[s * n_trials + m];
                let cn = slice_cnt[s];
                if (mask & (1 << s)) != 0 {
                    is_sum += sm;
                    is_sq += sq;
                    is_n += cn;
                } else {
                    oos_sum += sm;
                    oos_sq += sq;
                    oos_n += cn;
                }
            }

            let is_sr = sample_sharpe(is_sum, is_sq, is_n);
            let oos_sr = sample_sharpe(oos_sum, oos_sq, oos_n);
            if is_sr > best_is_sr {
                best_is_sr = is_sr;
                best_is_trial = m;
            }
            oos_srs[m] = oos_sr;
        }

        let winner_oos = oos_srs[best_is_trial];
        // Relative rank omega in (0, 1): fraction of trials strictly beaten + 1 all divided by (M + 1)
        let beaten = oos_srs.iter().filter(|&&v| v < winner_oos).count();
        let omega = ((beaten + 1) as f64) / ((n_trials + 1) as f64);
        let logit = libm::log(omega / (1.0 - omega));
        if logit <= 0.0 {
            overfit_count += 1;
        }
        rank_sum += omega;
        logit_sum += logit;
    }

    let c_f = total_combos.max(1) as f64;
    Ok(CscvPboResult {
        pbo: (overfit_count as f64) / c_f,
        mean_oos_relative_rank: rank_sum / c_f,
        mean_logit: logit_sum / c_f,
        combinations_evaluated: total_combos,
    })
}

/// Evaluates exact Combinatorially Symmetric Cross-Validation (`CSCV / PBO`) and returns both
/// [`CscvPboResult`] and the full distribution of partition overfitting logits $\lambda_c$ for
/// histogram rendering in multi-strategy tournament tearsheets.
///
/// # Errors
///
/// Propagates [`cscv_probability_of_backtest_overfitting`] input validation errors.
pub fn cscv_logit_samples(
    n_periods: usize,
    n_trials: usize,
    trial_returns: &[f64],
    n_slices: usize,
) -> Result<(CscvPboResult, Vec<f64>)> {
    let summary =
        cscv_probability_of_backtest_overfitting(n_periods, n_trials, trial_returns, n_slices)?;
    let half = n_slices / 2;
    let slice_len = n_periods / n_slices;
    let mut slice_sum = vec![0.0_f64; n_slices * n_trials];
    let mut slice_sq = vec![0.0_f64; n_slices * n_trials];
    let mut slice_cnt = vec![0_usize; n_slices];

    for s in 0..n_slices {
        let t0 = s * slice_len;
        let t1 = if s + 1 == n_slices {
            n_periods
        } else {
            (s + 1) * slice_len
        };
        slice_cnt[s] = t1 - t0;
        for t in t0..t1 {
            let row = t * n_trials;
            for m in 0..n_trials {
                let r = trial_returns[row + m];
                slice_sum[s * n_trials + m] += r;
                slice_sq[s * n_trials + m] += r * r;
            }
        }
    }

    let total_masks = 1_usize << n_slices;
    let mut logits = Vec::with_capacity(summary.combinations_evaluated);
    for mask in 0..total_masks {
        if (mask.count_ones() as usize) != half {
            continue;
        }
        let mut best_is_trial = 0_usize;
        let mut best_is_sr = f64::NEG_INFINITY;
        let mut oos_srs = vec![0.0_f64; n_trials];
        for m in 0..n_trials {
            let mut is_sum = 0.0_f64;
            let mut is_sq = 0.0_f64;
            let mut is_n = 0_usize;
            let mut oos_sum = 0.0_f64;
            let mut oos_sq = 0.0_f64;
            let mut oos_n = 0_usize;
            for s in 0..n_slices {
                let sm = slice_sum[s * n_trials + m];
                let sq = slice_sq[s * n_trials + m];
                let cn = slice_cnt[s];
                if (mask & (1 << s)) != 0 {
                    is_sum += sm;
                    is_sq += sq;
                    is_n += cn;
                } else {
                    oos_sum += sm;
                    oos_sq += sq;
                    oos_n += cn;
                }
            }
            let is_sr = sample_sharpe(is_sum, is_sq, is_n);
            let oos_sr = sample_sharpe(oos_sum, oos_sq, oos_n);
            if is_sr > best_is_sr {
                best_is_sr = is_sr;
                best_is_trial = m;
            }
            oos_srs[m] = oos_sr;
        }
        let winner_oos = oos_srs[best_is_trial];
        let beaten = oos_srs.iter().filter(|&&v| v < winner_oos).count();
        let omega = ((beaten + 1) as f64) / ((n_trials + 1) as f64);
        logits.push(libm::log(omega / (1.0 - omega)));
    }
    Ok((summary, logits))
}

fn sample_sharpe(sum: f64, sum_sq: f64, n: usize) -> f64 {
    if n < 2 {
        return 0.0;
    }
    let nf = n as f64;
    let mean = sum / nf;
    let var = ((sum_sq - nf * mean * mean) / (nf - 1.0)).max(0.0);
    let sd = libm::sqrt(var);
    if sd <= 1e-15 { 0.0 } else { mean / sd }
}

/// Estimates maximum strategy trade notional capacity before square-root market impact consumes
/// `max_impact_alpha_fraction` of gross `expected_alpha_bps`.
#[must_use]
pub fn estimate_sqrt_capacity_notional(
    adv_notional: f64,
    daily_vol: f64,
    y_coeff: f64,
    expected_alpha_bps: f64,
    max_impact_alpha_fraction: f64,
) -> f64 {
    if adv_notional <= 0.0
        || daily_vol <= 0.0
        || y_coeff <= 0.0
        || expected_alpha_bps <= 0.0
        || max_impact_alpha_fraction <= 0.0
    {
        return 0.0;
    }
    let impact_budget_frac = (expected_alpha_bps * 1e-4) * max_impact_alpha_fraction;
    let ratio = impact_budget_frac / (y_coeff * daily_vol);
    adv_notional * ratio * ratio
}

/// Computes bounded fractional-Kelly leverage $f = \text{clamp}(\eta \cdot \mu / \sigma^2, -L_{\max}, L_{\max})$.
#[must_use]
pub fn fractional_kelly_leverage(
    expected_excess_return: f64,
    annual_vol: f64,
    kelly_fraction: f64,
    max_leverage: f64,
) -> f64 {
    if annual_vol <= 1e-12 || kelly_fraction <= 0.0 || max_leverage <= 0.0 {
        return 0.0;
    }
    let raw = kelly_fraction * expected_excess_return / (annual_vol * annual_vol);
    raw.clamp(-max_leverage, max_leverage)
}

/// Volatility-targeting exposure scalar $\min(L_{\max}, \sigma_{\text{target}} / \hat{\sigma}_{\text{realized}})$.
#[must_use]
pub fn volatility_target_scale(
    target_annual_vol: f64,
    realized_annual_vol: f64,
    max_scale: f64,
) -> f64 {
    if target_annual_vol <= 0.0 || realized_annual_vol <= 1e-9 || max_scale <= 0.0 {
        return 0.0;
    }
    (target_annual_vol / realized_annual_vol).min(max_scale)
}

/// Constant-Proportion Portfolio Insurance (`CPPI`) drawdown-brake exposure scalar $\in [0.0, 1.0]$
/// reducing risk linearly to `0.0` as `current_drawdown_frac` approaches `max_allowed_drawdown_frac`.
#[must_use]
pub fn cppi_drawdown_brake_multiplier(
    current_drawdown_frac: f64,
    max_allowed_drawdown_frac: f64,
    cushion_multiplier: f64,
) -> f64 {
    if max_allowed_drawdown_frac <= 1e-9 || current_drawdown_frac >= max_allowed_drawdown_frac {
        return 0.0;
    }
    let cushion =
        (max_allowed_drawdown_frac - current_drawdown_frac.max(0.0)) / max_allowed_drawdown_frac;
    (cushion * cushion_multiplier.max(1.0)).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use stratyx_core::{Result, Side, SymbolId, UnixNanos};
    use stratyx_data::FillRecordRow;

    use crate::{
        ImplementationShortfallBreakdown, ImplementationShortfallInput, StreamingMarkoutWheel,
        ab_routing_min_sample_size, alpha_decay_half_life, compute_venue_scorecards,
        cppi_drawdown_brake_multiplier, cscv_probability_of_backtest_overfitting,
        deflated_sharpe_ratio, estimate_pre_trade_impact, pearson_ic, probabilistic_sharpe_ratio,
        purged_embargoed_kfold_splits, spearman_rank_ic,
    };

    #[test]
    fn pre_trade_perold_is_markout_wheel_scorecards_and_ab_power_pass() -> Result<()> {
        let pre = estimate_pre_trade_impact(1_000_000.0, 100_000_000.0, 0.02, 0.6, 1.5, 0.25)?;
        assert!((pre.expected_impact_bps - 12.0).abs() < 1e-9);

        let is = ImplementationShortfallBreakdown::compute(&ImplementationShortfallInput {
            side: Side::Buy,
            target_qty: 1_000.0,
            executed_qty: 800.0,
            decision_price: 100.0,
            arrival_price: 100.20,
            avg_fill_price: 100.50,
            horizon_close_price: 101.00,
            explicit_fees_cash: 15.0,
        })?;
        assert!((is.total_shortfall_cash - 615.0).abs() < 1e-10);

        let mut wheel = StreamingMarkoutWheel::new(vec![1_000_000, 10_000_000])?;
        wheel.record_fill(UnixNanos(1_000), Side::Buy, 100.0, 99.95, 100.00, -2.0);
        wheel.on_mid_tick(UnixNanos(2_000_000), 99.98);
        wheel.on_mid_tick(UnixNanos(12_000_000), 99.90); // Toxic adverse drop by +10ms!
        let prof = wheel.summary();
        assert!(prof.instantaneous_edge_bps > 4.0);
        assert!(prof.net_rebate_bps > 0.0);
        assert!(prof.curve[0].mean_markout_bps > 0.0);
        assert!(prof.curve[1].mean_markout_bps < 0.0);

        let sym = SymbolId::new("AAPL")?;
        let cards = compute_venue_scorecards(&[
            FillRecordRow {
                fill_ns: UnixNanos(1),
                venue: String::from("IEX_DARK"),
                symbol: sym,
                side: Side::Buy,
                qty: 200.0,
                fill_price: 100.00,
                mid_at_fill: 100.00,
                mid_plus_1s: 100.02,
                fee_cash: 0.18,
            },
            FillRecordRow {
                fill_ns: UnixNanos(2),
                venue: String::from("TOXIC_LIT"),
                symbol: sym,
                side: Side::Buy,
                qty: 200.0,
                fill_price: 100.01,
                mid_at_fill: 100.00,
                mid_plus_1s: 99.94,
                fee_cash: 0.60,
            },
        ]);
        assert_eq!(cards[0].venue, "IEX_DARK");
        assert!(ab_routing_min_sample_size(25.0, 3.0, 1.96, 0.8416) > 1_000);
        Ok(())
    }

    #[test]
    fn rank_ic_decay_purged_cv_psr_dsr_cscv_pbo_and_cppi_pass() -> Result<()> {
        assert!(
            (pearson_ic(&[1.0, 2.0, 3.0, 4.0], &[0.01, 0.02, 0.03, 0.04])? - 1.0).abs() < 1e-12
        );
        assert!(
            (spearman_rank_ic(&[1.0, 2.0, 100.0, 1_000.0], &[1.0, 2.0, 3.0, 4.0])? - 1.0).abs()
                < 1e-12
        );
        let hl = alpha_decay_half_life(&[1.0, 2.0, 4.0], &[0.08, 0.04, 0.01]);
        assert!(hl.is_some_and(|v| (v - 1.0).abs() < 0.05));

        let folds = purged_embargoed_kfold_splits(100, 5, 4, 2)?;
        assert_eq!(folds.len(), 5);
        // Middle fold [40..60) must purge [36..40) and embargo [60..62)!
        assert!(!folds[2].train_indices.contains(&38));
        assert!(!folds[2].train_indices.contains(&61));

        let psr = probabilistic_sharpe_ratio(0.15, 0.0, 252, 0.0, 3.0)?;
        let dsr = deflated_sharpe_ratio(0.15, 252, 0.0, 3.0, 100, 0.08)?;
        assert!(psr > 0.95 && dsr < psr);

        // CSCV / PBO: Trial 0 has genuine strong positive edge in every slice; Trials 1..3 are losers
        let mut mat = Vec::with_capacity(64 * 4);
        for t in 0..64 {
            let cyc = if t % 2 == 0 { 0.002 } else { 0.001 };
            mat.extend_from_slice(&[0.010 + cyc, -0.005 + cyc, -0.008 - cyc, -0.002 + cyc]);
        }
        let cscv = cscv_probability_of_backtest_overfitting(64, 4, &mat, 4)?;
        assert_eq!(cscv.combinations_evaluated, 6); // C(4, 2) = 6
        assert!(cscv.pbo < 0.05);
        assert_eq!(cppi_drawdown_brake_multiplier(0.15, 0.15, 2.0), 0.0);
        Ok(())
    }
}
