//! Multi-asset [`Universe`] workflow uniting OHLCV bars, pre-attached market benchmarks,
//! look-ahead-safe Point-in-Time (`PIT`) fundamentals, square-root impact backtesting
//! ([`Universe::backtest`]), multiple-testing `DSR` / `CSCV-PBO` strategy tournaments
//! ([`Universe::compare`]), and walk-forward out-of-sample validation ([`Universe::walk_forward`]).

use core::fmt;
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use stratyx_analytics::{
    BacktestTearsheetInput, BacktestTearsheetStats, CscvPboResult, PortfolioRiskMetrics,
    cscv_logit_samples, deflated_sharpe_ratio, format_date_or_step, probabilistic_sharpe_ratio,
    underwater_drawdown_from_equity,
};
use stratyx_core::{Bps, Error, Result, SymbolId};
use stratyx_data::{
    Bar, FundamentalPoint, FundamentalTimeline, parse_bars_csv, parse_fundamentals_csv,
};
use stratyx_reports::{
    BacktestReportConfig, Report, TournamentCandidateView, WalkForwardFoldView,
    build_backtest_tearsheet, build_tournament_tearsheet, build_walk_forward_tearsheet,
};
use stratyx_signals::fit_johansen_cointegration;
use stratyx_sim::{
    MultiAssetVectorBacktest, ValidationSplitMode, WalkForwardValidationResult,
    run_multi_asset_backtest, run_walk_forward_validation,
};
use stratyx_strategy::{AlphaInsight, KalmanPairsSignal, TsmomCarrySignal, UniverseCandidate};

use crate::show::Show;
use crate::strategy::StrategySpec;

/// Benchmark comparison mode for [`BacktestBuilder`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum BenchmarkSpec {
    /// Named benchmark series registered on [`Universe`] (e.g. `"SPY"`) or matching a universe symbol.
    Named(String),
    /// Passive `1/N` Equal-Weight Universe Buy-and-Hold baseline (drifting weights, zero rebalance friction).
    EqualWeightBuyAndHold,
    /// Explicit external period-return vector `(display_name, period_returns)`.
    CustomReturns {
        /// Display name shown in chart legends and scorecard header.
        name: String,
        /// Arithmetic period returns (`length == universe.n_periods()`).
        returns: Vec<f64>,
    },
}

/// Read-only causal bar & Point-in-Time (`PIT`) fundamental slice passed to [`Universe::custom_strategy`]
/// and [`Universe::backtest_custom`] at period index `t` (`0..n_periods`).
///
/// Guarantees **zero look-ahead bias**: only prices `0..=t`, realized returns `0..t`, and
/// fundamental filings with `known_at_ns <= timestamp_ns()` are accessible when deciding portfolio
/// weights for period `t -> t + 1`.
#[derive(Debug, Clone, Copy)]
pub struct BarStepContext<'a> {
    period_idx: usize,
    symbols: &'a [SymbolId],
    timestamp_ns: stratyx_core::UnixNanos,
    latest_closes: &'a [f64],
    causal_close_history: &'a [f64],
    causal_return_history: &'a [f64],
    fundamentals: &'a FundamentalTimeline,
}

impl<'a> BarStepContext<'a> {
    /// Current zero-based decision period index `t` (`0..n_periods`).
    #[must_use]
    pub const fn period_index(&self) -> usize {
        self.period_idx
    }

    /// Number of aligned universe assets (`N`).
    #[must_use]
    pub const fn n_assets(&self) -> usize {
        self.symbols.len()
    }

    /// Ordered universe [`SymbolId`] slice (`length == n_assets()`).
    #[must_use]
    pub const fn symbols(&self) -> &'a [SymbolId] {
        self.symbols
    }

    /// Bar close timestamp at decision step `t`.
    #[must_use]
    pub const fn timestamp_ns(&self) -> stratyx_core::UnixNanos {
        self.timestamp_ns
    }

    /// Close prices across all `n_assets()` at step `t`.
    #[must_use]
    pub const fn close_prices(&self) -> &'a [f64] {
        self.latest_closes
    }

    /// Row-major causal close-price history `(period_index() + 1) × n_assets()` up to and including `t`.
    #[must_use]
    pub const fn price_history(&self) -> &'a [f64] {
        self.causal_close_history
    }

    /// Row-major causal realized-return history `period_index() × n_assets()` observed strictly up to `t`.
    #[must_use]
    pub const fn return_history(&self) -> &'a [f64] {
        self.causal_return_history
    }

    /// Queries the latest Point-in-Time (`known_at_ns <= timestamp_ns()`) fundamental value for `(symbol, metric)`.
    #[must_use]
    pub fn fundamental(&self, symbol: SymbolId, metric: &str) -> Option<f64> {
        self.fundamentals
            .query_as_of(symbol, metric, self.timestamp_ns)
            .map(|p| p.value)
    }
}

/// Aligned multi-asset historical bar, benchmark, & Point-in-Time (`PIT`) fundamental research universe.
#[derive(Debug, Clone)]
pub struct Universe {
    symbols: Vec<SymbolId>,
    n_periods: usize,
    close_prices: Vec<f64>,
    close_timestamps: Vec<stratyx_core::UnixNanos>,
    period_returns: Vec<f64>,
    benchmarks: BTreeMap<String, Vec<f64>>,
    fundamentals: FundamentalTimeline,
    linear_cost_bps: Bps,
    sqrt_impact_y: f64,
}

impl Universe {
    /// Builds a multi-asset [`Universe`] directly from an OHLCV CSV string.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if CSV parsing fails or fewer than 3 aligned periods exist.
    pub fn from_bars_csv(csv_text: &str, price_scale: f64) -> Result<Self> {
        Self::builder().bars_csv(csv_text, price_scale).build()
    }

    /// Starts a fluent [`UniverseBuilder`].
    #[must_use]
    pub fn builder() -> UniverseBuilder {
        UniverseBuilder {
            bars_csv: None,
            price_scale: 100.0,
            benchmark_bars_csv: None,
            benchmark_price_scale: 100.0,
            benchmark_series: BTreeMap::new(),
            fundamentals_csv: None,
            linear_cost_whole_bps: 4,
            sqrt_impact_y: 0.35,
        }
    }

    /// Ordered tradable universe symbols.
    #[must_use]
    pub fn symbols(&self) -> &[SymbolId] {
        &self.symbols
    }

    /// Registered external benchmark names (such as `"SPY"` on [`crate::datasets::multi_asset_universe`]).
    #[must_use]
    pub fn benchmark_names(&self) -> Vec<&str> {
        self.benchmarks.keys().map(String::as_str).collect()
    }

    /// Returns a registered benchmark's `n_periods` return series by name, if present.
    #[must_use]
    pub fn benchmark_returns(&self, name: &str) -> Option<&[f64]> {
        self.benchmarks.get(name).map(Vec::as_slice)
    }

    /// Number of aligned return periods (`T`).
    #[must_use]
    pub const fn n_periods(&self) -> usize {
        self.n_periods
    }

    /// Row-major aligned close-price matrix (`(n_periods + 1) × symbols.len()`).
    #[must_use]
    pub fn close_prices(&self) -> &[f64] {
        &self.close_prices
    }

    /// Row-major aligned arithmetic return matrix (`n_periods × symbols.len()`).
    #[must_use]
    pub fn period_returns(&self) -> &[f64] {
        &self.period_returns
    }

    /// Chronological bar close timestamps (`length == n_periods + 1`).
    #[must_use]
    pub fn close_timestamps(&self) -> &[stratyx_core::UnixNanos] {
        &self.close_timestamps
    }

    /// Queries a look-ahead-safe Point-in-Time fundamental metric (`known_at_ns <= as_of`).
    #[must_use]
    pub fn fundamental_as_of(
        &self,
        symbol: SymbolId,
        metric: &str,
        as_of: stratyx_core::UnixNanos,
    ) -> Option<f64> {
        self.fundamentals
            .query_as_of(symbol, metric, as_of)
            .map(|p| p.value)
    }

    /// Configures a single-strategy vectorised multi-asset backtest.
    #[must_use]
    pub fn backtest(&self, strategy: StrategySpec) -> BacktestBuilder<'_> {
        BacktestBuilder {
            universe: self,
            strategy,
            initial_equity: 1_000_000.0,
            periods_per_year: 252.0,
            benchmark: None,
        }
    }

    /// Configures a vectorised multi-asset backtest directly from a user-supplied row-major
    /// (`n_periods × n_assets`) target weight matrix.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `name` is empty, `weights` contains non-finite values,
    /// or `weights.len() != self.n_periods() * self.symbols().len()`.
    pub fn backtest_weights(&self, name: &str, weights: Vec<f64>) -> Result<BacktestBuilder<'_>> {
        let expected = self.n_periods * self.symbols.len();
        if weights.len() != expected {
            return Err(Error::invalid(
                "custom_weights.shape",
                format!(
                    "expected {} weights ({} periods * {} assets), got {}",
                    expected,
                    self.n_periods,
                    self.symbols.len(),
                    weights.len()
                ),
            ));
        }
        let spec = StrategySpec::custom_weights(name, weights)?;
        Ok(self.backtest(spec))
    }

    /// Evaluates a user-authored causal step-by-step callback across `0..n_periods` (exposing only
    /// prices and PIT fundamentals visible at or before each step `t`) and packages the resulting
    /// trajectory as a [`StrategySpec::CustomWeights`] ready for [`Self::backtest`],
    /// [`Self::compare`], or [`Self::walk_forward`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `name` is empty or any step returns a vector whose length
    /// differs from `self.symbols().len()` or contains non-finite weights.
    pub fn custom_strategy<F>(&self, name: &str, mut step_fn: F) -> Result<StrategySpec>
    where
        F: FnMut(&BarStepContext<'_>) -> Vec<f64>,
    {
        let n_assets = self.symbols.len();
        let mut all_weights = Vec::with_capacity(self.n_periods * n_assets);
        for t in 0..self.n_periods {
            let ctx = BarStepContext {
                period_idx: t,
                symbols: &self.symbols,
                timestamp_ns: self.close_timestamps[t],
                latest_closes: &self.close_prices[t * n_assets..(t + 1) * n_assets],
                causal_close_history: &self.close_prices[..(t + 1) * n_assets],
                causal_return_history: &self.period_returns[..t * n_assets],
                fundamentals: &self.fundamentals,
            };
            let step_w = step_fn(&ctx);
            if step_w.len() != n_assets {
                return Err(Error::invalid(
                    "custom_strategy.step_weights",
                    format!(
                        "step {} returned {} weights, expected {} (one per symbol)",
                        t,
                        step_w.len(),
                        n_assets
                    ),
                ));
            }
            all_weights.extend_from_slice(&step_w);
        }
        StrategySpec::custom_weights(name, all_weights)
    }

    /// Configures a causal step-by-step custom strategy backtest ending in `.build()?`.
    ///
    /// # Errors
    ///
    /// Propagates [`Self::custom_strategy`] validation errors.
    pub fn backtest_custom<F>(&self, name: &str, step_fn: F) -> Result<BacktestBuilder<'_>>
    where
        F: FnMut(&BarStepContext<'_>) -> Vec<f64>,
    {
        let spec = self.custom_strategy(name, step_fn)?;
        Ok(self.backtest(spec))
    }

    /// Evaluates multiple candidate strategies side-by-side on identical costs, computing Bailey &
    /// López de Prado Deflated Sharpe Ratios (`DSR`) and Combinatorially Symmetric Cross-Validation
    /// (`CSCV / PBO`) overfitting probability.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `candidates` is empty or any strategy fails validation.
    pub fn compare(&self, candidates: &[(&str, StrategySpec)]) -> Result<StrategyComparison> {
        if candidates.is_empty() {
            return Err(Error::invalid(
                "universe.compare",
                "requires at least one candidate strategy",
            ));
        }

        let mut runs = Vec::with_capacity(candidates.len());
        for (label, spec) in candidates {
            let mut run = self.backtest(spec.clone()).build()?;
            run.results.strategy_name = (*label).to_owned();
            runs.push(run.results);
        }

        let n_trials = runs.len();
        let mean_sr = runs.iter().map(|r| r.annualized_sharpe).sum::<f64>() / (n_trials as f64);
        let sr_var = if n_trials > 1 {
            runs.iter()
                .map(|r| (r.annualized_sharpe - mean_sr) * (r.annualized_sharpe - mean_sr))
                .sum::<f64>()
                / ((n_trials - 1) as f64)
        } else {
            0.05
        };
        let sr_std = libm::sqrt(sr_var).max(0.05);

        for r in &mut runs {
            let per_step_sr = r.annualized_sharpe / libm::sqrt(252.0);
            let (sk, ku) = r.risk_metrics.as_ref().map_or((0.0, 3.0), |rm| {
                (rm.skewness, (rm.excess_kurtosis + 3.0).max(1.5))
            });
            if let Ok(dsr) = deflated_sharpe_ratio(
                per_step_sr,
                self.n_periods.max(4),
                sk,
                ku,
                n_trials,
                sr_std / libm::sqrt(252.0),
            )
            .or_else(|_| {
                deflated_sharpe_ratio(
                    per_step_sr,
                    self.n_periods.max(4),
                    0.0,
                    3.0,
                    n_trials,
                    sr_std / libm::sqrt(252.0),
                )
            }) {
                r.deflated_sharpe_prob = dsr;
            }
        }

        let (cscv, cscv_logits) = if n_trials >= 2 && self.n_periods >= 8 {
            let slices = if self.n_periods >= 200 {
                10
            } else if self.n_periods >= 16 {
                8
            } else {
                4
            };
            let mut matrix = vec![0.0_f64; self.n_periods * n_trials];
            for t in 0..self.n_periods {
                for (m, r) in runs.iter().enumerate() {
                    matrix[t * n_trials + m] = r.net_returns.get(t).copied().unwrap_or(0.0);
                }
            }
            match cscv_logit_samples(self.n_periods, n_trials, &matrix, slices) {
                Ok((res, logits)) => (Some(res), logits),
                Err(_) => (None, Vec::new()),
            }
        } else {
            (None, Vec::new())
        };

        let equity_labels: Vec<String> = self
            .close_timestamps
            .iter()
            .enumerate()
            .map(|(idx, &ts)| format_date_or_step(ts, idx))
            .collect();

        let views: Vec<TournamentCandidateView> = runs
            .iter()
            .map(|r| {
                let rm = r.risk_metrics.as_ref();
                let nf = self.n_periods.max(1) as f64;
                let eq_ratio = (r.final_equity / r.initial_equity.max(1.0)).max(1e-9);
                let fallback_cagr = libm::pow(eq_ratio, 252.0 / nf) - 1.0;
                TournamentCandidateView {
                    name: r.strategy_name.clone(),
                    cagr: rm.map_or(fallback_cagr, |m| m.annualized_return),
                    annual_vol: rm.map_or(0.15, |m| m.annualized_volatility),
                    sharpe: r.annualized_sharpe,
                    psr: r.probabilistic_sharpe_prob,
                    dsr: r.deflated_sharpe_prob,
                    sortino: rm.map_or(r.annualized_sharpe, |m| m.sortino_ratio),
                    calmar: rm.map_or(0.0, |m| m.calmar_ratio),
                    max_dd_pct: r.max_drawdown_pct,
                    cvar_99_pct: rm.map_or(0.0, |m| m.historical_cvar_99 * 100.0),
                    annual_turnover: r.mean_turnover * 252.0,
                    equity_curve: r.equity_curve.clone(),
                    drawdown_pct: underwater_drawdown_from_equity(&r.equity_curve),
                }
            })
            .collect();

        let report = build_tournament_tearsheet(
            self.symbols.len(),
            self.n_periods,
            &equity_labels,
            &views,
            cscv,
            &cscv_logits,
        );

        Ok(StrategyComparison {
            candidates: runs,
            cscv_pbo: cscv,
            report,
        })
    }

    /// Runs zero-lookahead Out-of-Sample Walk-Forward or Holdout validation across `candidates` (`U5`).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `candidates` is empty or `mode` exceeds universe length.
    pub fn walk_forward(
        &self,
        mode: ValidationSplitMode,
        candidates: &[(&str, StrategySpec)],
    ) -> Result<WalkForwardRun> {
        if candidates.is_empty() {
            return Err(Error::invalid(
                "universe.walk_forward",
                "requires at least one candidate strategy",
            ));
        }
        let n_assets = self.symbols.len();
        let mut weight_mats = Vec::with_capacity(candidates.len());
        let mut labels = Vec::with_capacity(candidates.len());
        for (lbl, spec) in candidates {
            spec.validate()?;
            labels.push((*lbl).to_owned());
            weight_mats.push(self.compute_weights(spec)?);
        }

        let sim_spec = MultiAssetVectorBacktest {
            initial_equity: 1_000_000.0,
            periods_per_year: 252.0,
            linear_cost_bps: self.linear_cost_bps,
            sqrt_impact_y: self.sqrt_impact_y,
            asset_volatilities: vec![0.016; n_assets],
            asset_adv_notional: vec![50_000_000.0; n_assets],
            carry_cost_per_period: vec![0.00005; n_assets],
        };
        let wf = run_walk_forward_validation(
            &sim_spec,
            mode,
            self.n_periods,
            n_assets,
            &weight_mats,
            &self.period_returns,
        )?;

        let fmt_idx = |idx: usize| -> String {
            let clamped = idx.min(self.close_timestamps.len().saturating_sub(1));
            self.close_timestamps.get(clamped).map_or_else(
                || format!("t={idx}"),
                |&ts| format_date_or_step(ts, clamped),
            )
        };

        let fold_views: Vec<WalkForwardFoldView> = wf
            .folds
            .iter()
            .map(|f| {
                let win_lbl = labels
                    .get(f.best_candidate_index)
                    .cloned()
                    .unwrap_or_else(|| f.best_candidate_index.to_string());
                WalkForwardFoldView {
                    fold_label: format!("Fold {}", f.fold_index + 1),
                    train_span: format!("{} .. {}", fmt_idx(f.train_start), fmt_idx(f.train_end)),
                    test_span: format!("{} .. {}", fmt_idx(f.test_start), fmt_idx(f.test_end)),
                    winner_label: win_lbl,
                    in_sample_sharpe: f.in_sample_sharpe,
                    out_of_sample_sharpe: f.out_of_sample_sharpe,
                }
            })
            .collect();

        let oos_len = wf.oos_result.equity_curve.len();
        let oos_start_idx = wf.folds.first().map_or(0, |f| f.test_start);
        let oos_labels: Vec<String> = (0..oos_len).map(|k| fmt_idx(oos_start_idx + k)).collect();
        let uw = underwater_drawdown_from_equity(&wf.oos_result.equity_curve);

        let report = build_walk_forward_tearsheet(
            n_assets,
            labels.len(),
            &oos_labels,
            &wf.oos_result.equity_curve,
            &uw,
            wf.mean_is_sharpe,
            wf.oos_sharpe,
            wf.sharpe_retention_ratio,
            wf.oos_result.max_drawdown_pct,
            wf.oos_result.total_cost_cash,
            &fold_views,
        );

        Ok(WalkForwardRun {
            validation: wf,
            candidate_labels: labels,
            report,
        })
    }

    pub(crate) fn resolve_benchmark(&self, spec: &BenchmarkSpec) -> Result<(String, Vec<f64>)> {
        match spec {
            BenchmarkSpec::EqualWeightBuyAndHold => {
                let n_assets = self.symbols.len();
                let mut cap = vec![1.0 / (n_assets as f64); n_assets];
                let mut rets = Vec::with_capacity(self.n_periods);
                for t in 0..self.n_periods {
                    let prev_tot: f64 = cap.iter().sum::<f64>().max(1e-12);
                    for (a, c) in cap.iter_mut().enumerate() {
                        *c = (*c * (1.0 + self.period_returns[t * n_assets + a])).max(1e-12);
                    }
                    let new_tot: f64 = cap.iter().sum::<f64>();
                    rets.push((new_tot / prev_tot) - 1.0);
                }
                Ok((String::from("1/N Universe B&H"), rets))
            }
            BenchmarkSpec::CustomReturns { name, returns } => {
                if name.trim().is_empty() {
                    return Err(Error::invalid(
                        "backtest.benchmark.name",
                        "benchmark display name cannot be empty",
                    ));
                }
                if returns.len() != self.n_periods || returns.iter().any(|r| !r.is_finite()) {
                    return Err(Error::invalid(
                        "backtest.benchmark.returns",
                        format!(
                            "benchmark returns must be finite and match universe.n_periods() ({}), got {}",
                            self.n_periods,
                            returns.len()
                        ),
                    ));
                }
                Ok((name.clone(), returns.clone()))
            }
            BenchmarkSpec::Named(raw) => {
                let trimmed = raw.trim();
                if trimmed.eq_ignore_ascii_case("equal_weight") || trimmed == "1/N" {
                    return self.resolve_benchmark(&BenchmarkSpec::EqualWeightBuyAndHold);
                }
                if let Some(series) = self.benchmarks.get(trimmed) {
                    return Ok((trimmed.to_owned(), series.clone()));
                }
                if let Some((k, series)) = self
                    .benchmarks
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case(trimmed))
                {
                    return Ok((k.clone(), series.clone()));
                }
                let n_assets = self.symbols.len();
                if let Some(col_idx) = self
                    .symbols
                    .iter()
                    .position(|s| s.to_string().eq_ignore_ascii_case(trimmed))
                {
                    let sym_name = self.symbols[col_idx].to_string();
                    let col_rets: Vec<f64> = (0..self.n_periods)
                        .map(|t| self.period_returns[t * n_assets + col_idx])
                        .collect();
                    return Ok((sym_name, col_rets));
                }
                let mut avail: Vec<String> = self.benchmarks.keys().cloned().collect();
                avail.extend(self.symbols.iter().map(ToString::to_string));
                avail.push(String::from("equal_weight"));
                Err(Error::invalid(
                    "backtest.benchmark",
                    format!(
                        "unknown benchmark '{trimmed}'; available benchmarks/symbols: {}",
                        avail.join(", ")
                    ),
                ))
            }
        }
    }

    fn compute_weights(&self, strategy: &StrategySpec) -> Result<Vec<f64>> {
        let n_assets = self.symbols.len();
        let mut weights = vec![0.0_f64; self.n_periods * n_assets];

        match strategy {
            StrategySpec::KalmanPairs {
                entry_z,
                exit_z,
                stop_z,
                gross_leverage,
            } => {
                if n_assets < 2 {
                    return Err(Error::invalid(
                        "kalman_pairs.universe",
                        "KalmanPairs requires a Universe with at least 2 assets",
                    ));
                }
                let mut kf = KalmanPairsSignal::new(*entry_z, *exit_z, *stop_z)?;
                for t in 0..self.n_periods {
                    let px_x = self.close_prices[t * n_assets];
                    let px_y = self.close_prices[t * n_assets + 1];
                    let (dir, beta, _z) = kf.on_pair_prices(px_x, px_y);
                    if dir != 0 {
                        let norm = (1.0 + beta.abs()).max(1e-6);
                        let d = f64::from(dir) * (*gross_leverage);
                        weights[t * n_assets] = -d * (beta / norm);
                        weights[t * n_assets + 1] = d * (1.0 / norm);
                    }
                }
            }
            StrategySpec::TrendCarry {
                lookback_bars,
                carry_weight,
                target_annual_vol,
            } => {
                let sig = TsmomCarrySignal::new(*target_annual_vol, *carry_weight, 1.5);
                let lb = (*lookback_bars)
                    .min(self.n_periods.saturating_sub(1))
                    .max(1);
                for t in lb..self.n_periods {
                    for a in 0..n_assets {
                        let p_now = self.close_prices[t * n_assets + a];
                        let p_old = self.close_prices[(t - lb) * n_assets + a].max(1e-9);
                        let ret_lb = (p_now / p_old) - 1.0;
                        let w = sig.target_weight(ret_lb, 0.02, 0.18) / (n_assets as f64);
                        weights[t * n_assets + a] = w;
                    }
                }
            }
            StrategySpec::CrossSectionalFactor {
                metric,
                quantile_fraction,
                gross_leverage,
            } => {
                let k_leg = ((n_assets as f64 * (*quantile_fraction)).ceil() as usize)
                    .clamp(1, n_assets / 2 + 1);
                for t in 0..self.n_periods {
                    let as_of = self.close_timestamps[t];
                    let snap = self.fundamentals.cross_section_as_of(metric, as_of);
                    let mut scored: Vec<(usize, f64)> = self
                        .symbols
                        .iter()
                        .enumerate()
                        .filter_map(|(idx, sym)| snap.get(sym).copied().map(|val| (idx, val)))
                        .collect();
                    if scored.len() >= 2 {
                        scored.sort_by(|a, b| a.1.total_cmp(&b.1));
                        let n_leg = k_leg.min(scored.len() / 2).max(1);
                        let leg_w = (0.5 * (*gross_leverage)) / (n_leg as f64);
                        for &(short_idx, _) in &scored[..n_leg] {
                            weights[t * n_assets + short_idx] = -leg_w;
                        }
                        for &(long_idx, _) in &scored[scored.len() - n_leg..] {
                            weights[t * n_assets + long_idx] = leg_w;
                        }
                    }
                }
            }
            StrategySpec::JohansenBasket {
                lookback_bars,
                entry_z,
                exit_z,
                gross_leverage,
            } => {
                if n_assets < 2 {
                    return Err(Error::invalid(
                        "johansen_basket.universe",
                        "JohansenBasket requires at least 2 assets",
                    ));
                }
                let win = (*lookback_bars).min(self.n_periods).max(2 * n_assets + 7);
                if self.n_periods >= win {
                    let mut active_dir = 0.0_f64;
                    for t in win..self.n_periods {
                        let start_row = (t + 1) - win;
                        let slice = &self.close_prices[start_row * n_assets..(t + 1) * n_assets];
                        if let Ok(joh) = fit_johansen_cointegration(win, n_assets, slice, 0) {
                            let sp = &joh.stationary_spread;
                            let sd = libm::sqrt(
                                (sp.iter().map(|v| v * v).sum::<f64>() / (sp.len() as f64))
                                    .max(1e-18),
                            );
                            let z = sp.last().copied().unwrap_or(0.0) / sd;
                            if z >= *entry_z {
                                active_dir = -1.0;
                            } else if z <= -*entry_z {
                                active_dir = 1.0;
                            } else if z.abs() <= *exit_z {
                                active_dir = 0.0;
                            }
                            for (a, &bw) in joh.dominant_weights.iter().enumerate() {
                                weights[t * n_assets + a] = active_dir * (*gross_leverage) * bw;
                            }
                        }
                    }
                }
            }
            StrategySpec::ModularPipeline {
                momentum_lookback,
                pipeline,
            } => {
                let lb = (*momentum_lookback)
                    .min(self.n_periods.saturating_sub(1))
                    .max(1);
                let mut current_vec: Vec<(SymbolId, f64)> =
                    self.symbols.iter().map(|&s| (s, 0.0)).collect();
                for t in lb..self.n_periods {
                    let candidates: Vec<UniverseCandidate> = self
                        .symbols
                        .iter()
                        .enumerate()
                        .map(|(a, &sym)| UniverseCandidate {
                            symbol: sym,
                            price: self.close_prices[t * n_assets + a],
                            adv_notional: 50_000_000.0,
                            spread_bps: 2.0,
                            annual_vol: 0.22,
                        })
                        .collect();
                    let insights: Vec<AlphaInsight> = self
                        .symbols
                        .iter()
                        .enumerate()
                        .map(|(a, &sym)| {
                            let p_now = self.close_prices[t * n_assets + a];
                            let p_old = self.close_prices[(t - lb) * n_assets + a].max(1e-9);
                            AlphaInsight {
                                symbol: sym,
                                expected_return: (p_now / p_old) - 1.0,
                                confidence: 0.75,
                                half_life_periods: 5.0,
                            }
                        })
                        .collect();
                    let allocs = pipeline.evaluate_step(&candidates, &insights, &current_vec, 0.0);
                    for (sym, _target_w, child_delta) in allocs {
                        if let Some(pos) = self.symbols.iter().position(|&s| s == sym) {
                            let next_w = current_vec[pos].1 + child_delta;
                            current_vec[pos].1 = next_w;
                            weights[t * n_assets + pos] = next_w;
                        }
                    }
                }
            }
            StrategySpec::CustomWeights {
                weights: custom, ..
            } => {
                let expected = self.n_periods * n_assets;
                if custom.len() != expected {
                    return Err(Error::invalid(
                        "custom_weights.shape",
                        format!(
                            "expected {} weights ({} periods * {} assets), got {}",
                            expected,
                            self.n_periods,
                            n_assets,
                            custom.len()
                        ),
                    ));
                }
                return Ok(custom.clone());
            }
            _ => {
                let eq_w = 1.0 / (n_assets as f64);
                weights.fill(eq_w);
            }
        }
        Ok(weights)
    }
}

/// Fluent builder for [`Universe`] ending in `.build()?`.
#[derive(Debug, Clone)]
pub struct UniverseBuilder {
    bars_csv: Option<String>,
    price_scale: f64,
    benchmark_bars_csv: Option<String>,
    benchmark_price_scale: f64,
    benchmark_series: BTreeMap<String, Vec<f64>>,
    fundamentals_csv: Option<String>,
    linear_cost_whole_bps: i32,
    sqrt_impact_y: f64,
}

impl UniverseBuilder {
    /// Supplies multi-asset OHLCV bars CSV text and `price_scale`.
    #[must_use]
    pub fn bars_csv(mut self, csv_text: &str, price_scale: f64) -> Self {
        self.bars_csv = Some(csv_text.to_owned());
        self.price_scale = price_scale;
        self
    }

    /// Registers one or more non-traded market benchmark OHLCV bar series (such as `"SPY"`)
    /// alongside the universe so `.benchmark("SPY")` works without polluting tradable asset weights.
    #[must_use]
    pub fn benchmark_bars_csv(mut self, csv_text: &str, price_scale: f64) -> Self {
        self.benchmark_bars_csv = Some(csv_text.to_owned());
        self.benchmark_price_scale = price_scale;
        self
    }

    /// Registers a pre-computed named benchmark period-return vector (`length == n_periods`).
    #[must_use]
    pub fn benchmark_series(mut self, name: &str, period_returns: Vec<f64>) -> Self {
        self.benchmark_series
            .insert(name.to_owned(), period_returns);
        self
    }

    /// Attaches look-ahead-safe Point-in-Time (`PIT`) fundamentals CSV (`symbol,period_end_ns,known_at_ns,metric,value`).
    #[must_use]
    pub fn fundamentals_csv(mut self, csv_text: &str) -> Self {
        self.fundamentals_csv = Some(csv_text.to_owned());
        self
    }

    /// Configures transaction cost assumptions `(linear_whole_bps, sqrt_impact_y)`.
    #[must_use]
    pub const fn transaction_costs(mut self, linear_whole_bps: i32, sqrt_impact_y: f64) -> Self {
        self.linear_cost_whole_bps = linear_whole_bps;
        self.sqrt_impact_y = sqrt_impact_y;
        self
    }

    /// Validates inputs, aligns multi-asset timestamps, and constructs [`Universe`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if bars are missing, misaligned, or contain look-ahead violations.
    pub fn build(self) -> Result<Universe> {
        let raw_csv = self.bars_csv.ok_or_else(|| {
            Error::invalid(
                "universe.bars_csv",
                "bars_csv is required to build Universe",
            )
        })?;
        let all_bars = parse_bars_csv(&raw_csv, self.price_scale)?;
        let mut grouped: BTreeMap<SymbolId, Vec<Bar>> = BTreeMap::new();
        for b in all_bars {
            grouped.entry(b.symbol).or_default().push(b);
        }
        if grouped.is_empty() {
            return Err(Error::invalid(
                "universe.symbols",
                "no valid symbols found in bars CSV",
            ));
        }
        for series in grouped.values_mut() {
            series.sort_by_key(|b| b.close_ns);
        }

        let min_bars = grouped.values().map(Vec::len).min().unwrap_or(0);
        if min_bars < 4 {
            return Err(Error::invalid(
                "universe.periods",
                "each symbol in Universe requires at least 4 chronological bars",
            ));
        }

        let symbols: Vec<SymbolId> = grouped.keys().copied().collect();
        let n_assets = symbols.len();
        let n_periods = min_bars - 1;
        let mut close_prices = vec![0.0_f64; min_bars * n_assets];
        let mut close_timestamps = Vec::with_capacity(min_bars);

        for t in 0..min_bars {
            for (a, sym) in symbols.iter().enumerate() {
                let bar = &grouped[sym][t];
                if a == 0 {
                    close_timestamps.push(bar.close_ns);
                }
                close_prices[t * n_assets + a] = (bar.close.0 as f64) / self.price_scale;
            }
        }

        let mut period_returns = vec![0.0_f64; n_periods * n_assets];
        for t in 0..n_periods {
            for a in 0..n_assets {
                let p0 = close_prices[t * n_assets + a].max(1e-9);
                let p1 = close_prices[(t + 1) * n_assets + a];
                period_returns[t * n_assets + a] = (p1 / p0) - 1.0;
            }
        }

        let mut benchmarks = self.benchmark_series;
        for (bm_name, bm_rets) in &benchmarks {
            if bm_rets.len() != n_periods || bm_rets.iter().any(|r| !r.is_finite()) {
                return Err(Error::invalid(
                    "universe.benchmark_series",
                    format!("benchmark '{bm_name}' must contain {n_periods} finite period returns"),
                ));
            }
        }
        if let Some(bm_csv) = self.benchmark_bars_csv {
            let bm_bars = parse_bars_csv(&bm_csv, self.benchmark_price_scale)?;
            let mut bm_grouped: BTreeMap<SymbolId, Vec<Bar>> = BTreeMap::new();
            for b in bm_bars {
                bm_grouped.entry(b.symbol).or_default().push(b);
            }
            for (sym, mut series) in bm_grouped {
                series.sort_by_key(|b| b.close_ns);
                if series.len() < min_bars {
                    return Err(Error::invalid(
                        "universe.benchmark_bars",
                        format!(
                            "benchmark '{sym}' has {} bars, expected at least {min_bars}",
                            series.len()
                        ),
                    ));
                }
                let mut rets = Vec::with_capacity(n_periods);
                for t in 0..n_periods {
                    let p0 = ((series[t].close.0 as f64) / self.benchmark_price_scale).max(1e-9);
                    let p1 = (series[t + 1].close.0 as f64) / self.benchmark_price_scale;
                    rets.push((p1 / p0) - 1.0);
                }
                benchmarks.insert(sym.to_string(), rets);
            }
        }

        let mut fundamentals = FundamentalTimeline::new();
        if let Some(f_csv) = self.fundamentals_csv {
            let pts: Vec<FundamentalPoint> = parse_fundamentals_csv(&f_csv)?;
            for pt in pts {
                fundamentals.insert(pt);
            }
        }

        Ok(Universe {
            symbols,
            n_periods,
            close_prices,
            close_timestamps,
            period_returns,
            benchmarks,
            fundamentals,
            linear_cost_bps: Bps::from_whole_bps(self.linear_cost_whole_bps.max(0)),
            sqrt_impact_y: self.sqrt_impact_y.max(0.0),
        })
    }
}

/// Fluent builder for [`Universe::backtest`] ending in `.build()?`.
#[derive(Debug, Clone)]
pub struct BacktestBuilder<'a> {
    universe: &'a Universe,
    strategy: StrategySpec,
    initial_equity: f64,
    periods_per_year: f64,
    benchmark: Option<BenchmarkSpec>,
}

impl<'a> BacktestBuilder<'a> {
    /// Sets initial portfolio equity in quote currency (`> 0`).
    #[must_use]
    pub const fn initial_equity(mut self, cash: f64) -> Self {
        self.initial_equity = cash;
        self
    }

    /// Sets annualization frequency (`252.0` daily, `365.0` crypto daily).
    #[must_use]
    pub const fn periods_per_year(mut self, periods: f64) -> Self {
        self.periods_per_year = periods;
        self
    }

    /// Attaches a named benchmark (such as `"SPY"` registered via [`UniverseBuilder::benchmark_bars_csv`],
    /// a symbol in [`Universe::symbols`], or `"equal_weight"` / `"1/N"`).
    #[must_use]
    pub fn benchmark(mut self, name: &str) -> Self {
        if name.trim().eq_ignore_ascii_case("equal_weight") || name.trim() == "1/N" {
            self.benchmark = Some(BenchmarkSpec::EqualWeightBuyAndHold);
        } else {
            self.benchmark = Some(BenchmarkSpec::Named(name.to_owned()));
        }
        self
    }

    /// Compares the strategy against a passive **`1/N` Equal-Weight Universe Buy-and-Hold** baseline.
    #[must_use]
    pub fn equal_weight_benchmark(mut self) -> Self {
        self.benchmark = Some(BenchmarkSpec::EqualWeightBuyAndHold);
        self
    }

    /// Compares the strategy against an ad-hoc external period-return series (`length == universe.n_periods()`).
    #[must_use]
    pub fn benchmark_returns(mut self, name: &str, returns: Vec<f64>) -> Self {
        self.benchmark = Some(BenchmarkSpec::CustomReturns {
            name: name.to_owned(),
            returns,
        });
        self
    }

    /// Sets or clears an explicit [`BenchmarkSpec`].
    #[must_use]
    pub fn benchmark_spec(mut self, spec: Option<BenchmarkSpec>) -> Self {
        self.benchmark = spec;
        self
    }

    /// Runs the vectorised multi-asset backtest with square-root impact and builds [`BacktestRun`].
    ///
    /// # Errors
    ///
    /// Propagates strategy, benchmark, or simulation validation errors.
    pub fn build(self) -> Result<BacktestRun> {
        self.strategy.validate()?;
        let resolved_bm = self
            .benchmark
            .as_ref()
            .map(|spec| self.universe.resolve_benchmark(spec))
            .transpose()?;

        let n_assets = self.universe.symbols.len();
        let weights = self.universe.compute_weights(&self.strategy)?;

        let asset_vols = vec![0.016; n_assets];
        let asset_advs = vec![50_000_000.0; n_assets];
        let asset_carry = vec![0.00005; n_assets];

        let sim_spec = MultiAssetVectorBacktest {
            initial_equity: self.initial_equity,
            periods_per_year: self.periods_per_year,
            linear_cost_bps: self.universe.linear_cost_bps,
            sqrt_impact_y: self.universe.sqrt_impact_y,
            asset_volatilities: asset_vols.clone(),
            asset_adv_notional: asset_advs.clone(),
            carry_cost_per_period: asset_carry.clone(),
        };
        let sim_res = run_multi_asset_backtest(
            &sim_spec,
            self.universe.n_periods,
            n_assets,
            &weights,
            &self.universe.period_returns,
        )?;

        let risk_metrics =
            PortfolioRiskMetrics::from_returns(&sim_res.net_returns, self.periods_per_year, 0.0)
                .ok();
        let (sk, ku) = risk_metrics.as_ref().map_or((0.0, 3.0), |rm| {
            (rm.skewness, (rm.excess_kurtosis + 3.0).max(1.5))
        });
        let per_step_sr = sim_res.annualized_sharpe / libm::sqrt(self.periods_per_year);
        let psr =
            probabilistic_sharpe_ratio(per_step_sr, 0.0, self.universe.n_periods.max(4), sk, ku)
                .or_else(|_| {
                    probabilistic_sharpe_ratio(
                        per_step_sr,
                        0.0,
                        self.universe.n_periods.max(4),
                        0.0,
                        3.0,
                    )
                })
                .unwrap_or(0.5);
        let final_eq = sim_res
            .equity_curve
            .last()
            .copied()
            .unwrap_or(self.initial_equity);

        let sym_names: Vec<String> = self
            .universe
            .symbols
            .iter()
            .map(ToString::to_string)
            .collect();
        let bm_ref = resolved_bm
            .as_ref()
            .map(|(name, rets)| (name.as_str(), rets.as_slice()));

        let tearsheet_stats = BacktestTearsheetStats::compute(&BacktestTearsheetInput {
            symbols: &sym_names,
            close_timestamps: &self.universe.close_timestamps,
            target_weights: &weights,
            asset_returns: &self.universe.period_returns,
            net_returns: &sim_res.net_returns,
            gross_returns: &sim_res.gross_returns,
            benchmark: bm_ref,
            initial_equity: self.initial_equity,
            periods_per_year: self.periods_per_year,
            risk_free_per_period: 0.0,
            linear_cost_rate: self.universe.linear_cost_bps.as_fraction(),
            sqrt_impact_y: self.universe.sqrt_impact_y,
            asset_volatilities: &asset_vols,
            asset_adv_notional: &asset_advs,
            carry_cost_per_period: &asset_carry,
        })?;

        let strat_name = self.strategy.display_name();
        let report = build_backtest_tearsheet(
            &BacktestReportConfig {
                strategy_name: &strat_name,
                symbols: &sym_names,
                target_weights: &weights,
                initial_equity: self.initial_equity,
                periods_per_year: self.periods_per_year,
                linear_cost_bps: (self.universe.linear_cost_bps.0 as f64) / 10.0,
                sqrt_impact_y: self.universe.sqrt_impact_y,
                benchmark_name: bm_ref.map(|(n, _)| n),
            },
            &tearsheet_stats,
        );

        let results = BacktestMetrics {
            strategy_name: strat_name,
            initial_equity: self.initial_equity,
            final_equity: final_eq,
            annualized_sharpe: sim_res.annualized_sharpe,
            probabilistic_sharpe_prob: psr,
            deflated_sharpe_prob: psr,
            max_drawdown_pct: sim_res.max_drawdown_pct,
            mean_turnover: sim_res.mean_turnover,
            total_cost_cash: sim_res.total_cost_cash,
            risk_metrics,
            tearsheet: Some(tearsheet_stats),
            equity_curve: sim_res.equity_curve,
            net_returns: sim_res.net_returns,
        };

        Ok(BacktestRun { results, report })
    }
}

/// Numerical telemetry emitted by [`BacktestBuilder::build`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct BacktestMetrics {
    /// Strategy display title.
    pub strategy_name: String,
    /// Starting portfolio equity.
    pub initial_equity: f64,
    /// Ending net portfolio equity.
    pub final_equity: f64,
    /// Annualized net Sharpe ratio.
    pub annualized_sharpe: f64,
    /// Probabilistic Sharpe Ratio (`PSR > 0`).
    pub probabilistic_sharpe_prob: f64,
    /// Multiple-testing Deflated Sharpe Ratio (`DSR`).
    pub deflated_sharpe_prob: f64,
    /// Peak-to-trough percentage drawdown.
    pub max_drawdown_pct: f64,
    /// Mean one-way portfolio turnover per period.
    pub mean_turnover: f64,
    /// Cumulative cash transaction & impact costs paid.
    pub total_cost_cash: f64,
    /// Optional downside & tail-VaR metrics (`Sortino`, `Calmar`, `Omega`, `CVaR`, `Cornish-Fisher`).
    #[serde(default)]
    pub risk_metrics: Option<PortfolioRiskMetrics>,
    /// Comprehensive 45+ metric institutional tearsheet analytics, monthly grid, drawdown episodes, and asset attribution.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tearsheet: Option<BacktestTearsheetStats>,
    /// Period-by-period equity curve.
    pub equity_curve: Vec<f64>,
    /// Period-by-period net returns.
    pub net_returns: Vec<f64>,
}

/// Single-strategy backtest output combining `.results` ([`BacktestMetrics`]) and `.report`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct BacktestRun {
    /// Numerical backtest metrics.
    pub results: BacktestMetrics,
    /// Presentation-ready blotter & HTML5 tearsheet.
    pub report: Report,
}

impl Show for BacktestRun {
    fn report(&self) -> &Report {
        &self.report
    }
}

impl fmt::Display for BacktestRun {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.report, f)
    }
}

/// Multi-strategy tournament output with `DSR` & `CSCV / PBO` overfitting diagnostics.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct StrategyComparison {
    /// Per-candidate backtest metrics with multiple-trial `DSR`.
    pub candidates: Vec<BacktestMetrics>,
    /// Combinatorially Symmetric Cross-Validation (`CSCV / PBO`) overfitting result when `N >= 2`.
    pub cscv_pbo: Option<CscvPboResult>,
    /// Multi-series comparison blotter & HTML5 tearsheet.
    pub report: Report,
}

impl Show for StrategyComparison {
    fn report(&self) -> &Report {
        &self.report
    }
}

impl fmt::Display for StrategyComparison {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.report, f)
    }
}

/// Out-of-sample Walk-Forward or Holdout validation output (`Display` + `.to_html()` + `.show()`, `U5`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct WalkForwardRun {
    /// Per-fold winners, stitched OOS equity/returns, and Sharpe retention metrics.
    pub validation: WalkForwardValidationResult,
    /// Candidate strategy labels.
    pub candidate_labels: Vec<String>,
    /// Presentation-ready blotter & HTML5 tearsheet.
    pub report: Report,
}

impl Show for WalkForwardRun {
    fn report(&self) -> &Report {
        &self.report
    }
}

impl fmt::Display for WalkForwardRun {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.report, f)
    }
}
