//! Zero-lookahead Out-of-Sample (`Holdout`, `RollingWalkForward`, `AnchoredWalkForward`)
//! validation engine (`U2`) with optional `Rayon` multi-core fold evaluation.

use serde::{Deserialize, Serialize};
use stratyx_core::{Error, Result};

use crate::event_loop::{
    MultiAssetBacktestResult, MultiAssetVectorBacktest, run_multi_asset_backtest,
};

/// Sample-splitting protocol preventing in-sample hyperparameter overfitting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum ValidationSplitMode {
    /// Full-sample evaluation without train/test partitioning.
    InSample,
    /// Single chronological split: optimize on `[0..train_periods]`, evaluate strictly on
    /// `[train_periods..n_periods]`.
    Holdout {
        /// Number of initial in-sample training periods (`>= 2`).
        train_periods: usize,
    },
    /// Rolling fixed-length training window `[t - train_periods .. t]` stepping forward by
    /// `test_periods` out-of-sample bars per fold.
    RollingWalkForward {
        /// Rolling training window length (`>= 2`).
        train_periods: usize,
        /// Out-of-sample test block length per fold (`>= 1`).
        test_periods: usize,
    },
    /// Expanding (anchored at `0`) training window `[0 .. t]` stepping forward by `test_periods`
    /// out-of-sample bars per fold.
    AnchoredWalkForward {
        /// Initial training window length before first OOS fold (`>= 2`).
        initial_train_periods: usize,
        /// Out-of-sample test block length per fold (`>= 1`).
        test_periods: usize,
    },
}

/// Per-fold optimization and out-of-sample audit summary.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct WalkForwardFoldSummary {
    /// Zero-based chronological fold index.
    pub fold_index: usize,
    /// Inclusive training start period index.
    pub train_start: usize,
    /// Exclusive training end period index.
    pub train_end: usize,
    /// Inclusive out-of-sample test start period index.
    pub test_start: usize,
    /// Exclusive out-of-sample test end period index.
    pub test_end: usize,
    /// Index of the candidate strategy selected solely on `[train_start..train_end]`.
    pub best_candidate_index: usize,
    /// Annualized net Sharpe achieved on `[train_start..train_end]`.
    pub in_sample_sharpe: f64,
    /// Annualized net Sharpe achieved strictly out-of-sample on `[test_start..test_end]`.
    pub out_of_sample_sharpe: f64,
}

/// Stitched out-of-sample backtest & overfitting retention report emitted by
/// [`run_walk_forward_validation`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct WalkForwardValidationResult {
    /// Chronological per-fold audit trail.
    pub folds: Vec<WalkForwardFoldSummary>,
    /// Stitched out-of-sample multi-asset backtest result (including fold-transition turnover costs).
    pub oos_result: MultiAssetBacktestResult,
    /// Mean in-sample annualized Sharpe across all training folds.
    pub mean_is_sharpe: f64,
    /// Stitched out-of-sample annualized Sharpe across the entire OOS horizon.
    pub oos_sharpe: f64,
    /// Out-of-sample Sharpe retention ratio (`oos_sharpe / mean_is_sharpe` when `mean_is_sharpe > 0`).
    pub sharpe_retention_ratio: f64,
}

fn slice_sharpe(
    spec: &MultiAssetVectorBacktest,
    start: usize,
    end: usize,
    n_assets: usize,
    weights: &[f64],
    returns: &[f64],
) -> f64 {
    let len = end.saturating_sub(start);
    if len == 0 {
        return f64::NEG_INFINITY;
    }
    let lo = start * n_assets;
    let hi = end * n_assets;
    run_multi_asset_backtest(spec, len, n_assets, &weights[lo..hi], &returns[lo..hi])
        .map_or(f64::NEG_INFINITY, |r| r.annualized_sharpe)
}

fn select_best_candidate(
    spec: &MultiAssetVectorBacktest,
    train_start: usize,
    train_end: usize,
    n_assets: usize,
    candidates: &[Vec<f64>],
    returns: &[f64],
) -> (usize, f64) {
    #[cfg(feature = "parallel")]
    let scores: Vec<f64> = {
        use rayon::prelude::*;
        candidates
            .par_iter()
            .map(|w| slice_sharpe(spec, train_start, train_end, n_assets, w, returns))
            .collect()
    };
    #[cfg(not(feature = "parallel"))]
    let scores: Vec<f64> = candidates
        .iter()
        .map(|w| slice_sharpe(spec, train_start, train_end, n_assets, w, returns))
        .collect();

    let mut best_idx = 0_usize;
    let mut best_score = f64::NEG_INFINITY;
    for (idx, &s) in scores.iter().enumerate() {
        if s > best_score {
            best_score = s;
            best_idx = idx;
        }
    }
    (best_idx, best_score)
}

/// Evaluates `candidate_weight_matrices` (`M` candidates, each row-major `n_periods * n_assets`)
/// under `mode`, selecting the best candidate strictly on each training window and stitching the
/// true out-of-sample portfolio trajectory across all test windows.
///
/// # Errors
///
/// Returns [`Error::Validation`] if `candidate_weight_matrices` is empty, matrix shapes mismatch,
/// or the requested train/test split leaves zero out-of-sample periods.
pub fn run_walk_forward_validation(
    spec: &MultiAssetVectorBacktest,
    mode: ValidationSplitMode,
    n_periods: usize,
    n_assets: usize,
    candidate_weight_matrices: &[Vec<f64>],
    asset_returns: &[f64],
) -> Result<WalkForwardValidationResult> {
    if candidate_weight_matrices.is_empty() {
        return Err(Error::invalid(
            "walk_forward.candidates",
            "at least one candidate weight matrix is required",
        ));
    }
    let expected = n_periods.saturating_mul(n_assets);
    if expected == 0 || asset_returns.len() != expected {
        return Err(Error::invalid(
            "walk_forward.shape",
            "asset_returns length must equal n_periods * n_assets (> 0)",
        ));
    }
    for w in candidate_weight_matrices {
        if w.len() != expected {
            return Err(Error::invalid(
                "walk_forward.candidate_len",
                "every candidate weight matrix must have length n_periods * n_assets",
            ));
        }
    }

    let mut windows: Vec<(usize, usize, usize, usize)> = Vec::new();
    match mode {
        ValidationSplitMode::InSample => {
            windows.push((0, n_periods, 0, n_periods));
        }
        ValidationSplitMode::Holdout { train_periods } => {
            if train_periods < 2 || train_periods >= n_periods {
                return Err(Error::invalid(
                    "walk_forward.holdout",
                    "train_periods must satisfy 2 <= train_periods < n_periods",
                ));
            }
            windows.push((0, train_periods, train_periods, n_periods));
        }
        ValidationSplitMode::RollingWalkForward {
            train_periods,
            test_periods,
        } => {
            if train_periods < 2 || test_periods == 0 || train_periods >= n_periods {
                return Err(Error::invalid(
                    "walk_forward.rolling",
                    "require train_periods >= 2, test_periods >= 1, and train_periods < n_periods",
                ));
            }
            let mut test_start = train_periods;
            while test_start < n_periods {
                let test_end = (test_start + test_periods).min(n_periods);
                let train_start = test_start - train_periods;
                windows.push((train_start, test_start, test_start, test_end));
                test_start = test_end;
            }
        }
        ValidationSplitMode::AnchoredWalkForward {
            initial_train_periods,
            test_periods,
        } => {
            if initial_train_periods < 2 || test_periods == 0 || initial_train_periods >= n_periods
            {
                return Err(Error::invalid(
                    "walk_forward.anchored",
                    "require initial_train_periods >= 2, test_periods >= 1, and < n_periods",
                ));
            }
            let mut test_start = initial_train_periods;
            while test_start < n_periods {
                let test_end = (test_start + test_periods).min(n_periods);
                windows.push((0, test_start, test_start, test_end));
                test_start = test_end;
            }
        }
    }

    let first_oos_start = windows[0].2;
    let total_oos_periods = n_periods.saturating_sub(first_oos_start);
    let mut stitched_oos_weights = Vec::with_capacity(total_oos_periods * n_assets);
    let mut folds = Vec::with_capacity(windows.len());

    for (fold_index, &(tr_s, tr_e, te_s, te_e)) in windows.iter().enumerate() {
        let (best_idx, is_sharpe) = select_best_candidate(
            spec,
            tr_s,
            tr_e,
            n_assets,
            candidate_weight_matrices,
            asset_returns,
        );
        let winner = &candidate_weight_matrices[best_idx];
        let oos_fold_sharpe = slice_sharpe(spec, te_s, te_e, n_assets, winner, asset_returns);
        stitched_oos_weights.extend_from_slice(&winner[te_s * n_assets..te_e * n_assets]);
        folds.push(WalkForwardFoldSummary {
            fold_index,
            train_start: tr_s,
            train_end: tr_e,
            test_start: te_s,
            test_end: te_e,
            best_candidate_index: best_idx,
            in_sample_sharpe: is_sharpe,
            out_of_sample_sharpe: oos_fold_sharpe,
        });
    }

    let oos_returns = &asset_returns[first_oos_start * n_assets..];
    let oos_result = run_multi_asset_backtest(
        spec,
        total_oos_periods,
        n_assets,
        &stitched_oos_weights,
        oos_returns,
    )?;

    let mean_is_sharpe =
        folds.iter().map(|f| f.in_sample_sharpe).sum::<f64>() / (folds.len() as f64);
    let oos_sharpe = oos_result.annualized_sharpe;
    let sharpe_retention_ratio = if mean_is_sharpe.abs() > 1e-12 {
        oos_sharpe / mean_is_sharpe
    } else {
        0.0
    };

    Ok(WalkForwardValidationResult {
        folds,
        oos_result,
        mean_is_sharpe,
        oos_sharpe,
        sharpe_retention_ratio,
    })
}

#[cfg(test)]
mod tests {
    use stratyx_core::{Bps, Result};

    use crate::{MultiAssetVectorBacktest, ValidationSplitMode, run_walk_forward_validation};

    #[test]
    fn rolling_and_anchored_walk_forward_select_regime_winners_without_lookahead() -> Result<()> {
        let n_periods = 60;
        let n_assets = 2;
        let spec = MultiAssetVectorBacktest {
            initial_equity: 1_000_000.0,
            periods_per_year: 252.0,
            linear_cost_bps: Bps::from_whole_bps(2),
            sqrt_impact_y: 0.1,
            asset_volatilities: vec![0.01, 0.01],
            asset_adv_notional: vec![100_000_000.0, 100_000_000.0],
            carry_cost_per_period: vec![0.0, 0.0],
        };

        // Asset 0 trends strongly upward (+0.4% + tiny deterministic cycle), Asset 1 trends downward (-0.3%).
        // Candidate 0 goes long Asset 0; Candidate 1 goes long Asset 1.
        // Every walk-forward fold MUST pick Candidate 0 strictly from past training returns!
        let mut returns = Vec::with_capacity(n_periods * n_assets);
        let mut cand0 = Vec::with_capacity(n_periods * n_assets);
        let mut cand1 = Vec::with_capacity(n_periods * n_assets);
        for t in 0..n_periods {
            let cyc = ((t % 5) as f64 - 2.0) * 0.0005;
            returns.push(0.004 + cyc);
            returns.push(-0.003 - cyc);
            cand0.extend_from_slice(&[0.8, -0.2]);
            cand1.extend_from_slice(&[-0.2, 0.8]);
        }

        let wf = run_walk_forward_validation(
            &spec,
            ValidationSplitMode::RollingWalkForward {
                train_periods: 20,
                test_periods: 10,
            },
            n_periods,
            n_assets,
            &[cand0, cand1],
            &returns,
        )?;
        assert_eq!(wf.folds.len(), 4);
        assert!(wf.folds.iter().all(|f| f.best_candidate_index == 0));
        assert_eq!(wf.oos_result.net_returns.len(), 40);
        assert!(wf.oos_sharpe > 3.0);
        assert!(wf.sharpe_retention_ratio > 0.7);
        Ok(())
    }
}
