//! Comprehensive institutional backtest tearsheet analytics (`BacktestTearsheetStats`) and
//! closed-loop L3 microstructure PnL decomposition (`L3TearsheetStats`).
//!
//! Computes 45+ performance, downside, tail-risk, benchmark-relative, friction-waterfall,
//! calendar-seasonality (`Year × Month + YTD`), Top-5 drawdown episode, return-distribution,
//! per-asset attribution, and L3 spread-capture vs. inventory-drift metrics in pure Rust
//! (`wasm32-unknown-unknown` compatible).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use stratyx_core::{Error, Result, Side, UnixNanos};

use crate::alpha::{estimate_sqrt_capacity_notional, probabilistic_sharpe_ratio};

const NANOS_PER_DAY: u64 = 86_400_000_000_000;
/// Minimum epoch nanosecond threshold (`1980-01-01T00:00:00Z`) distinguishing real calendar
/// timestamps from synthetic bar-index timestamps (`t = 10, 20, ...`) in unit tests.
const MIN_REAL_CALENDAR_NS: u64 = 315_532_800_000_000_000;

/// Converts `UnixNanos` into `(year, month 1..=12, day 1..=31)` UTC when `ts >= 1980-01-01`,
/// using Howard Hinnant's exact `civil_from_days` algorithm (`O(1)`, leap-year exact).
#[must_use]
pub fn unix_nanos_to_ymd(ts: UnixNanos) -> Option<(i32, u32, u32)> {
    if ts.0 < MIN_REAL_CALENDAR_NS {
        return None;
    }
    let z = ((ts.0 / NANOS_PER_DAY) as i64) + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u32;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let mut y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    if m <= 2 {
        y += 1;
    }
    Some((y as i32, m, d))
}

/// Formats a bar timestamp as `"YYYY-MM-DD"` when real calendar nanoseconds are supplied, or
/// `"t={fallback_index}"` for synthetic integer test timestamps.
#[must_use]
pub fn format_date_or_step(ts: UnixNanos, fallback_index: usize) -> String {
    if let Some((y, m, d)) = unix_nanos_to_ymd(ts) {
        format!("{y:04}-{m:02}-{d:02}")
    } else {
        format!("t={fallback_index}")
    }
}

/// Formats an intraday timestamp as `"HH:MM:SS.mmm"` when real calendar nanoseconds are supplied,
/// or `"+{ms:.2}ms"` relative to `origin_ns` for microsecond/millisecond fixtures.
#[must_use]
pub fn format_intraday_time(ts: UnixNanos, origin_ns: UnixNanos) -> String {
    if ts.0 >= MIN_REAL_CALENDAR_NS {
        let day_ns = ts.0 % NANOS_PER_DAY;
        let total_ms = day_ns / 1_000_000;
        let ms = total_ms % 1_000;
        let total_sec = total_ms / 1_000;
        let sec = total_sec % 60;
        let min = (total_sec / 60) % 60;
        let hr = (total_sec / 3_600) % 24;
        format!("{hr:02}:{min:02}:{sec:02}.{ms:03}")
    } else {
        let delta_ns = ts.0.saturating_sub(origin_ns.0);
        if delta_ns >= 1_000_000_000 {
            format!("+{:.3}s", (delta_ns as f64) / 1e9)
        } else {
            format!("+{:.2}ms", (delta_ns as f64) / 1e6)
        }
    }
}

/// Standardized full-column performance, downside, tail-loss, and sizing statistics evaluated
/// identically for `Strategy (Net)`, `Strategy (Gross)`, and an optional `Benchmark`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PerformanceColumnStats {
    /// Column display name (`"Strategy (Net)"`, `"Strategy (Gross)"`, `"SPY"`).
    pub label: String,
    /// Compounded cumulative return fraction (`(final / initial) - 1.0`).
    pub cumulative_return: f64,
    /// Compounded annualized geometric growth rate (`CAGR`).
    pub cagr: f64,
    /// Simple annualized arithmetic return (`mean * periods_per_year`).
    pub annualized_arithmetic_return: f64,
    /// Mean single-period arithmetic return.
    pub mean_period_return: f64,
    /// Annualized return volatility.
    pub annualized_volatility: f64,
    /// Annualized downside semi-deviation below `risk_free_per_period`.
    pub downside_deviation: f64,
    /// Annualized Sharpe Ratio.
    pub sharpe_ratio: f64,
    /// Lo (2002) / QuantStats autocorrelation-penalized Smart Sharpe Ratio.
    pub smart_sharpe_ratio: f64,
    /// Bailey & López de Prado Probabilistic Sharpe Ratio `P(SR > 0)`.
    pub probabilistic_sharpe_ratio: f64,
    /// Annualized Sortino Ratio.
    pub sortino_ratio: f64,
    /// Autocorrelation-penalized Smart Sortino Ratio.
    pub smart_sortino_ratio: f64,
    /// Calmar Ratio (`cagr / max_drawdown_frac`).
    pub calmar_ratio: f64,
    /// Keating & Shadwick Omega Ratio.
    pub omega_ratio: f64,
    /// Schwager Gain-to-Pain Ratio ($\sum r_t / \sum |r_t^-|$).
    pub gain_to_pain_ratio: f64,
    /// Common Sense Ratio (`profit_factor * tail_ratio`).
    pub common_sense_ratio: f64,
    /// Tail Ratio (`|Q95| / |Q05|`).
    pub tail_ratio: f64,
    /// Gross profit over gross loss (`sum(r > 0) / |sum(r < 0)|`).
    pub profit_factor: f64,
    /// Average winning period divided by average losing period magnitude.
    pub payoff_ratio: f64,
    /// CPC Index (`profit_factor * win_rate * payoff_ratio`).
    pub cpc_index: f64,
    /// Fraction of strictly positive return periods (`[0, 1]`).
    pub win_rate: f64,
    /// Fraction of positive calendar months (`None` when timestamps are synthetic).
    pub positive_months_pct: Option<f64>,
    /// Percentage of periods with active market exposure (`[0, 100]`).
    pub time_in_market_pct: f64,
    /// Highest single-period return fraction.
    pub best_period_return: f64,
    /// Lowest single-period return fraction.
    pub worst_period_return: f64,
    /// Highest compounded calendar-month return fraction (`None` when timestamps are synthetic).
    pub best_month_return: Option<f64>,
    /// Lowest compounded calendar-month return fraction (`None` when timestamps are synthetic).
    pub worst_month_return: Option<f64>,
    /// Highest compounded calendar-year return fraction (`None` when timestamps are synthetic).
    pub best_year_return: Option<f64>,
    /// Lowest compounded calendar-year return fraction (`None` when timestamps are synthetic).
    pub worst_year_return: Option<f64>,
    /// Longest consecutive positive-return streak.
    pub max_consecutive_wins: usize,
    /// Longest consecutive negative-return streak.
    pub max_consecutive_losses: usize,
    /// Maximum peak-to-trough percentage drawdown (`[0, 100]`).
    pub max_drawdown_pct: f64,
    /// Mean underwater drawdown depth across underwater observations (`[0, 100]`).
    pub avg_drawdown_pct: f64,
    /// Longest peak-to-recovery (or peak-to-end) underwater span in periods.
    pub max_drawdown_duration_periods: usize,
    /// Martin Ulcer Index ($\sqrt{\frac{1}{N}\sum D_t^2}$, in percentage points `[0, 100]`).
    pub ulcer_index_pct: f64,
    /// Ulcer Performance Index / Martin Ratio (`excess_cagr / ulcer_index_frac`).
    pub ulcer_performance_index: f64,
    /// 95% Conditional Drawdown-at-Risk (`CDaR 95%`, mean of worst 5% underwater depths, in `%`).
    pub cdar_95_pct: f64,
    /// KeyQuant Serenity Index penalizing Ulcer Index and tail `CDaR`.
    pub serenity_index: f64,
    /// Third standardized moment (skewness).
    pub skewness: f64,
    /// Fourth standardized excess moment (`kurtosis - 3`).
    pub excess_kurtosis: f64,
    /// First-order lag-1 return autocorrelation $\rho_1 \in [-1, 1]$.
    pub autocorr_lag1: f64,
    /// Historical 95% Value-at-Risk (positive loss `%`).
    pub var_95_pct: f64,
    /// Historical 95% Expected Shortfall / `CVaR` (positive loss `%`).
    pub cvar_95_pct: f64,
    /// Historical 99% Value-at-Risk (positive loss `%`).
    pub var_99_pct: f64,
    /// Historical 99% Expected Shortfall / `CVaR` (positive loss `%`).
    pub cvar_99_pct: f64,
    /// Four-moment 99% Cornish–Fisher fat-tail Value-at-Risk (positive loss `%`).
    pub cornish_fisher_var_99_pct: f64,
    /// Unconstrained continuous Kelly leverage fraction ($\mu / \sigma^2$, clamped to `[-5, 5]`).
    pub kelly_fraction: f64,
    /// Half-Kelly conservative sizing fraction (`0.5 * kelly_fraction`).
    pub half_kelly_fraction: f64,
}

/// Benchmark-relative attribution metrics ($\alpha$, $\beta$, Up/Down Capture, Tracking Error, `IR`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct BenchmarkRelativeStats {
    /// Benchmark identifier (`"SPY"`, `"1/N Universe B&H"`, etc.).
    pub benchmark_name: String,
    /// Jensen's annualized alpha ($\alpha$).
    pub alpha_annualized: f64,
    /// Full-sample market beta ($\beta$).
    pub beta: f64,
    /// Conditional beta during positive benchmark periods ($r_b > 0$).
    pub upside_beta: f64,
    /// Conditional beta during negative benchmark periods ($r_b < 0$).
    pub downside_beta: f64,
    /// Upside capture ratio (`%`, e.g. `112.4` means capturing 112.4% of benchmark up-moves).
    pub upside_capture_pct: f64,
    /// Downside capture ratio (`%`, lower is better; `< 100` means losing less than benchmark).
    pub downside_capture_pct: f64,
    /// Linear Pearson return correlation $\rho \in [-1, 1]$.
    pub correlation: f64,
    /// Coefficient of determination $R^2 = \rho^2 \in [0, 1]$.
    pub r_squared: f64,
    /// Compounded annualized active return (`strategy.cagr - benchmark.cagr`).
    pub active_return_annualized: f64,
    /// Annualized active return volatility ($\sigma(r_p - r_b)\sqrt{P}$).
    pub tracking_error_annualized: f64,
    /// Annualized Information Ratio (`mean(active) / std(active) * sqrt(P)`).
    pub information_ratio: f64,
}

/// Peak-to-valley-to-recovery underwater drawdown episode.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct DrawdownEpisode {
    /// Severity rank (`1` = deepest drawdown).
    pub rank: usize,
    /// Equity index of high-water peak.
    pub peak_index: usize,
    /// Equity index of maximum trough.
    pub valley_index: usize,
    /// Equity index where peak was reclaimed (`None` if still underwater at end of sample).
    pub recovery_index: Option<usize>,
    /// Formatted peak date or step label.
    pub peak_label: String,
    /// Formatted valley date or step label.
    pub valley_label: String,
    /// Formatted recovery date (`"Ongoing"` if unrecovered).
    pub recovery_label: String,
    /// Peak-to-valley percentage loss (`> 0.0`, e.g. `9.45` for `-9.45%`).
    pub depth_pct: f64,
    /// Periods from peak to valley.
    pub decline_periods: usize,
    /// Periods from valley back to recovery (`None` if ongoing).
    pub recovery_periods: Option<usize>,
    /// Total underwater duration in periods.
    pub total_periods: usize,
}

/// Single calendar year row (`Jan..Dec` + compounded `YTD`) in a Monthly Returns Heatmap.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct MonthlyReturnRow {
    /// Four-digit UTC calendar year.
    pub year: i32,
    /// Compounded monthly percentage returns (`Jan` = index `0` .. `Dec` = index `11`).
    pub months_pct: [Option<f64>; 12],
    /// Compounded full-year / YTD percentage return.
    pub ytd_pct: f64,
}

/// Calendar-year comparison bar (`Strategy Net` vs. `Strategy Gross` vs. optional `Benchmark`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct YearlyReturnBar {
    /// Four-digit UTC calendar year.
    pub year: i32,
    /// Compounded net strategy return (`%`).
    pub net_pct: f64,
    /// Compounded gross strategy return (`%`).
    pub gross_pct: f64,
    /// Compounded benchmark return (`%`, when benchmark is active).
    pub benchmark_pct: Option<f64>,
}

/// Per-asset exposure, turnover, gross alpha, friction drag, and net PnL contribution row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct AssetAttributionRow {
    /// Asset symbol.
    pub symbol: String,
    /// Mean signed portfolio weight (`%`).
    pub mean_weight_pct: f64,
    /// Mean gross (`|w|`) portfolio allocation (`%`).
    pub mean_abs_weight_pct: f64,
    /// Share of active periods held long (`[0, 100]`).
    pub long_share_pct: f64,
    /// Annualized one-way turnover contributed by this asset (`x/yr`).
    pub annualized_turnover: f64,
    /// Cumulative gross dollar PnL before transaction friction (`$`).
    pub gross_pnl_cash: f64,
    /// Cumulative dollar friction (spread + sqrt-impact + carry, `$`, `>= 0`).
    pub cost_drag_cash: f64,
    /// Cumulative net dollar PnL contributed by this asset (`$`).
    pub net_pnl_cash: f64,
    /// Percentage of active periods where signed position aligned with asset return (`[0, 100]`).
    pub hit_rate_pct: f64,
}

/// Empirical return histogram bins paired with a matched Gaussian density overlay and VaR lines.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ReturnDistributionStats {
    /// Bin center percentage returns.
    pub bin_centers_pct: Vec<f64>,
    /// Observed period count in each bin.
    pub empirical_counts: Vec<f64>,
    /// Expected period count under a matched Normal($\mu, \sigma$) bell curve.
    pub normal_fit_counts: Vec<f64>,
    /// Signed 95% Historical VaR threshold (`%`, negative).
    pub var_95_line_pct: f64,
    /// Signed 99% Historical CVaR threshold (`%`, negative).
    pub cvar_99_line_pct: f64,
    /// Signed 99% Cornish–Fisher VaR threshold (`%`, negative).
    pub cf_var_99_line_pct: f64,
}

/// Portfolio exposure trajectories, exact 4-part Gross-to-Net cost bridge, and capacity diagnostics.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct TradingFrictionStats {
    /// Count of periods with non-zero portfolio rebalancing (`sum |dw| > 1e-6`).
    pub rebalance_count: usize,
    /// Time-averaged gross leverage ($\sum |w_i|$).
    pub mean_gross_leverage: f64,
    /// Peak gross leverage ($\max_t \sum |w_i|$).
    pub max_gross_leverage: f64,
    /// Time-averaged signed net exposure ($\sum w_i$).
    pub mean_net_exposure: f64,
    /// Time-averaged long book weight ($\sum_{w>0} w_i$).
    pub mean_long_exposure: f64,
    /// Time-averaged short book weight ($\sum_{w<0} w_i \le 0$).
    pub mean_short_exposure: f64,
    /// Period-by-period long exposure (`>= 0`).
    pub long_exposure_series: Vec<f64>,
    /// Period-by-period short exposure (`<= 0`).
    pub short_exposure_series: Vec<f64>,
    /// Period-by-period signed net exposure.
    pub net_exposure_series: Vec<f64>,
    /// Period-by-period gross leverage (`>= 0`).
    pub gross_leverage_series: Vec<f64>,
    /// Annualized one-way portfolio turnover (`x / yr`).
    pub annualized_turnover: f64,
    /// Total gross dollar profit generated prior to trading friction (`$`).
    pub gross_pnl_cash: f64,
    /// Dollar cost of proportional half-spread & commissions (`$`).
    pub linear_spread_fee_cash: f64,
    /// Dollar cost of non-linear square-root market impact (`$`).
    pub sqrt_impact_cash: f64,
    /// Dollar cost of short borrow / perpetual funding carry (`$`).
    pub borrow_carry_cash: f64,
    /// Total net dollar profit (`final_equity - initial_equity`, `$`).
    pub net_pnl_cash: f64,
    /// Annualized CAGR drag from trading friction (`bps / yr`).
    pub annualized_cost_drag_bps: f64,
    /// Percentage of gross alpha retained net of all trading friction (`%`).
    pub friction_retention_pct: f64,
    /// Estimated maximum AUM capacity (`$`) before square-root impact consumes 50% of gross alpha.
    pub estimated_capacity_usd: f64,
}

/// Complete institutional analytics bundle powering the 6-section Stratyx Backtest Tearsheet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct BacktestTearsheetStats {
    /// Formatted date/step labels for equity & drawdown series (`length == n_periods + 1`).
    pub equity_labels: Vec<String>,
    /// Formatted date/step labels for period series (`length == n_periods`).
    pub period_labels: Vec<String>,
    /// Net-of-cost dollar equity curve (`length == n_periods + 1`).
    pub net_equity_curve: Vec<f64>,
    /// Gross-of-cost dollar equity curve (`length == n_periods + 1`).
    pub gross_equity_curve: Vec<f64>,
    /// Optional benchmark dollar equity curve anchored at `initial_equity` (`length == n_periods + 1`).
    pub benchmark_equity_curve: Option<Vec<f64>>,
    /// Net strategy underwater drawdown trajectory (`%`, `<= 0`).
    pub net_drawdown_pct: Vec<f64>,
    /// Optional benchmark underwater drawdown trajectory (`%`, `<= 0`).
    pub benchmark_drawdown_pct: Option<Vec<f64>>,
    /// Full metrics column for `Strategy (Net)`.
    pub net_stats: PerformanceColumnStats,
    /// Full metrics column for `Strategy (Gross)`.
    pub gross_stats: PerformanceColumnStats,
    /// Optional full metrics column for `Benchmark`.
    pub benchmark_stats: Option<PerformanceColumnStats>,
    /// Optional benchmark-relative attribution ($\alpha$, $\beta$, Capture, `IR`).
    pub relative_stats: Option<BenchmarkRelativeStats>,
    /// Exposure, 4-part Gross-to-Net cost waterfall, and capacity diagnostics.
    pub friction: TradingFrictionStats,
    /// Per-asset PnL, turnover, and cost attribution sorted by net dollar contribution.
    pub asset_attribution: Vec<AssetAttributionRow>,
    /// Top-5 deepest underwater drawdown episodes.
    pub top_drawdowns: Vec<DrawdownEpisode>,
    /// Calendar `Year × Month + YTD` return rows (empty only when timestamps are synthetic).
    pub monthly_returns: Vec<MonthlyReturnRow>,
    /// Per-month (`Jan..Dec`) percentage of positive years across the backtest span.
    pub monthly_win_rates_pct: [Option<f64>; 12],
    /// Calendar-year grouped return bars.
    pub yearly_returns: Vec<YearlyReturnBar>,
    /// Sliding window length (in periods) used for rolling stability charts.
    pub rolling_window: usize,
    /// Date labels aligned to the end of each rolling window.
    pub rolling_labels: Vec<String>,
    /// Rolling annualized Sharpe Ratio of `Strategy (Net)`.
    pub rolling_sharpe: Vec<f64>,
    /// Optional rolling annualized Sharpe Ratio of `Benchmark`.
    pub rolling_benchmark_sharpe: Option<Vec<f64>>,
    /// Rolling annualized volatility (`%`) of `Strategy (Net)`.
    pub rolling_volatility_pct: Vec<f64>,
    /// Optional rolling annualized volatility (`%`) of `Benchmark`.
    pub rolling_benchmark_volatility_pct: Option<Vec<f64>>,
    /// Optional rolling beta of `Strategy (Net)` to `Benchmark`.
    pub rolling_beta: Option<Vec<f64>>,
    /// Empirical daily/period return histogram with Normal overlay and VaR lines.
    pub distribution: ReturnDistributionStats,
}

/// Input specification to compute [`BacktestTearsheetStats`].
#[derive(Debug, Clone)]
pub struct BacktestTearsheetInput<'a> {
    /// Ordered tradable asset names (`length == n_assets`).
    pub symbols: &'a [String],
    /// Bar close timestamps (`length == n_periods + 1`).
    pub close_timestamps: &'a [UnixNanos],
    /// Row-major `n_periods × n_assets` target portfolio weights.
    pub target_weights: &'a [f64],
    /// Row-major `n_periods × n_assets` realized asset arithmetic returns.
    pub asset_returns: &'a [f64],
    /// Realized net-of-cost portfolio arithmetic returns (`length == n_periods`).
    pub net_returns: &'a [f64],
    /// Realized gross-of-cost portfolio arithmetic returns (`length == n_periods`).
    pub gross_returns: &'a [f64],
    /// Optional `(benchmark_name, benchmark_period_returns)` (`length == n_periods`).
    pub benchmark: Option<(&'a str, &'a [f64])>,
    /// Initial portfolio equity (`> 0`).
    pub initial_equity: f64,
    /// Annualization frequency (`252.0` daily, `365.0` crypto).
    pub periods_per_year: f64,
    /// Per-period risk-free rate (`0.0` by default).
    pub risk_free_per_period: f64,
    /// Proportional half-spread + commission fraction (`Bps::as_fraction()`).
    pub linear_cost_rate: f64,
    /// Square-root impact multiplier $Y$.
    pub sqrt_impact_y: f64,
    /// Per-asset period volatility (`length == n_assets`).
    pub asset_volatilities: &'a [f64],
    /// Per-asset period Average Dollar Volume (`ADV`, `length == n_assets`).
    pub asset_adv_notional: &'a [f64],
    /// Per-asset period short-borrow / carry rate (`length == n_assets`).
    pub carry_cost_per_period: &'a [f64],
}

impl BacktestTearsheetStats {
    /// Computes the complete [`BacktestTearsheetStats`] suite from backtest trajectories.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if dimensions mismatch or fewer than 3 return periods exist.
    pub fn compute(input: &BacktestTearsheetInput<'_>) -> Result<Self> {
        let n_periods = input.net_returns.len();
        let n_assets = input.symbols.len();
        if n_periods < 3 || n_assets == 0 {
            return Err(Error::invalid(
                "tearsheet_stats.shape",
                "requires at least 3 return periods and 1 asset",
            ));
        }
        if input.gross_returns.len() != n_periods
            || input.close_timestamps.len() != n_periods + 1
            || input.target_weights.len() != n_periods * n_assets
            || input.asset_returns.len() != n_periods * n_assets
            || input.asset_volatilities.len() != n_assets
            || input.asset_adv_notional.len() != n_assets
            || input.carry_cost_per_period.len() != n_assets
        {
            return Err(Error::invalid(
                "tearsheet_stats.dimensions",
                "backtest input arrays have inconsistent period/asset dimensions",
            ));
        }
        if let Some((_, bm_rets)) = input.benchmark
            && bm_rets.len() != n_periods
        {
            return Err(Error::invalid(
                "tearsheet_stats.benchmark",
                "benchmark return series length must match n_periods",
            ));
        }

        let equity_labels: Vec<String> = input
            .close_timestamps
            .iter()
            .enumerate()
            .map(|(idx, &ts)| format_date_or_step(ts, idx))
            .collect();
        let period_labels: Vec<String> = equity_labels[1..].to_vec();
        let period_timestamps = &input.close_timestamps[1..];

        let net_equity_curve = compound_equity(input.initial_equity, input.net_returns);
        let gross_equity_curve = compound_equity(input.initial_equity, input.gross_returns);
        let benchmark_equity_curve = input
            .benchmark
            .map(|(_, bm)| compound_equity(input.initial_equity, bm));

        let net_drawdown_pct = underwater_pct(&net_equity_curve);
        let benchmark_drawdown_pct = benchmark_equity_curve.as_deref().map(underwater_pct);

        // Exposure trajectories & exact dollar friction attribution along the realized net equity path
        let mut prev_w = vec![0.0_f64; n_assets];
        let mut long_exp = Vec::with_capacity(n_periods);
        let mut short_exp = Vec::with_capacity(n_periods);
        let mut net_exp = Vec::with_capacity(n_periods);
        let mut gross_lev = Vec::with_capacity(n_periods);
        let mut active_mask = Vec::with_capacity(n_periods);

        let mut rebalance_count = 0_usize;
        let mut total_one_way_turnover = 0.0_f64;
        let mut raw_linear_cash = 0.0_f64;
        let mut raw_impact_cash = 0.0_f64;
        let mut raw_carry_cash = 0.0_f64;
        let mut raw_gross_cash = 0.0_f64;

        let mut asset_w_sum = vec![0.0_f64; n_assets];
        let mut asset_abs_w_sum = vec![0.0_f64; n_assets];
        let mut asset_long_cnt = vec![0_usize; n_assets];
        let mut asset_active_cnt = vec![0_usize; n_assets];
        let mut asset_hit_cnt = vec![0_usize; n_assets];
        let mut asset_turnover_sum = vec![0.0_f64; n_assets];
        let mut asset_gross_cash = vec![0.0_f64; n_assets];
        let mut asset_cost_cash = vec![0.0_f64; n_assets];

        for (t, &eq_t) in net_equity_curve.iter().enumerate().take(n_periods) {
            let row = t * n_assets;
            let mut l_sum = 0.0_f64;
            let mut s_sum = 0.0_f64;
            let mut step_dw = 0.0_f64;

            for i in 0..n_assets {
                let w = input.target_weights[row + i];
                let r = input.asset_returns[row + i];
                let dw = (w - prev_w[i]).abs();
                step_dw += dw;

                if w > 0.0 {
                    l_sum += w;
                } else if w < 0.0 {
                    s_sum += w;
                }

                asset_w_sum[i] += w;
                asset_abs_w_sum[i] += w.abs();
                if w.abs() > 1e-8 {
                    asset_active_cnt[i] += 1;
                    if w > 0.0 {
                        asset_long_cnt[i] += 1;
                    }
                    if w * r > 0.0 {
                        asset_hit_cnt[i] += 1;
                    }
                }
                asset_turnover_sum[i] += 0.5 * dw;

                let trade_notional = dw * eq_t;
                let adv = input.asset_adv_notional[i].max(1.0);
                let impact_frac = input.sqrt_impact_y
                    * input.asset_volatilities[i].max(0.0)
                    * libm::sqrt(trade_notional / adv);

                let lin_c = dw * input.linear_cost_rate * eq_t;
                let imp_c = dw * impact_frac * eq_t;
                let car_c = w.abs() * input.carry_cost_per_period[i] * eq_t;
                let gr_c = w * r * eq_t;

                raw_linear_cash += lin_c;
                raw_impact_cash += imp_c;
                raw_carry_cash += car_c;
                raw_gross_cash += gr_c;

                asset_gross_cash[i] += gr_c;
                asset_cost_cash[i] += lin_c + imp_c + car_c;
                prev_w[i] = w;
            }

            if step_dw > 1e-6 {
                rebalance_count += 1;
            }
            total_one_way_turnover += 0.5 * step_dw;
            let g = l_sum + s_sum.abs();
            active_mask.push(g > 1e-6);
            long_exp.push(l_sum);
            short_exp.push(s_sum);
            net_exp.push(l_sum + s_sum);
            gross_lev.push(g);
        }

        let nf = n_periods as f64;
        let final_net_eq = net_equity_curve
            .last()
            .copied()
            .unwrap_or(input.initial_equity);
        let net_pnl_cash = final_net_eq - input.initial_equity;
        let raw_total_cost = raw_linear_cash + raw_impact_cash + raw_carry_cash;
        // Exact dollar bridge: gross_pnl_cash = net_pnl_cash + total_realized_cost_cash
        // (preserving exact step-dollar cost shares along the realized capital path!)
        let gross_pnl_cash = net_pnl_cash + raw_total_cost;
        let gross_scale = if raw_gross_cash.abs() > 1e-9 {
            gross_pnl_cash / raw_gross_cash
        } else {
            1.0
        };

        let net_stats = compute_column_stats(
            "Strategy (Net)",
            input.net_returns,
            period_timestamps,
            &active_mask,
            input.periods_per_year,
            input.risk_free_per_period,
        );
        let gross_stats = compute_column_stats(
            "Strategy (Gross)",
            input.gross_returns,
            period_timestamps,
            &active_mask,
            input.periods_per_year,
            input.risk_free_per_period,
        );
        let benchmark_stats = input.benchmark.map(|(bm_name, bm_rets)| {
            let bm_active = vec![true; n_periods];
            compute_column_stats(
                bm_name,
                bm_rets,
                period_timestamps,
                &bm_active,
                input.periods_per_year,
                input.risk_free_per_period,
            )
        });

        let relative_stats = match (input.benchmark, benchmark_stats.as_ref()) {
            (Some((bm_name, bm_rets)), Some(bm_col)) => Some(compute_relative_stats(
                bm_name,
                input.net_returns,
                bm_rets,
                &net_stats,
                bm_col,
                input.periods_per_year,
                input.risk_free_per_period,
            )),
            _ => None,
        };

        // Capacity estimate: aggregate active ADV & volatility weighted by mean abs allocation
        let total_abs_w: f64 = asset_abs_w_sum.iter().sum::<f64>().max(1e-9);
        let eff_adv: f64 = (0..n_assets)
            .map(|i| (asset_abs_w_sum[i] / total_abs_w) * input.asset_adv_notional[i])
            .sum();
        let eff_vol: f64 = (0..n_assets)
            .map(|i| (asset_abs_w_sum[i] / total_abs_w) * input.asset_volatilities[i])
            .sum();
        let mean_turnover = total_one_way_turnover / nf;
        let gross_alpha_per_rebal_bps = if mean_turnover > 1e-6 {
            ((gross_stats.mean_period_return - input.risk_free_per_period).max(0.0001)
                / mean_turnover)
                * 10_000.0
        } else {
            15.0
        };
        let trade_cap = estimate_sqrt_capacity_notional(
            eff_adv.max(1_000_000.0),
            eff_vol.max(0.005),
            input.sqrt_impact_y.max(0.1),
            gross_alpha_per_rebal_bps.clamp(2.0, 120.0),
            0.50,
        );
        let estimated_capacity_usd = if mean_turnover > 1e-4 {
            (trade_cap / mean_turnover.clamp(0.02, 1.0)).clamp(250_000.0, 2_500_000_000.0)
        } else {
            (eff_adv * 0.05).clamp(1_000_000.0, 2_500_000_000.0)
        };

        let friction_retention_pct = if gross_pnl_cash > 1e-6 {
            ((net_pnl_cash / gross_pnl_cash) * 100.0).clamp(-100.0, 100.0)
        } else if net_pnl_cash >= 0.0 {
            100.0
        } else {
            0.0
        };

        let friction = TradingFrictionStats {
            rebalance_count,
            mean_gross_leverage: gross_lev.iter().sum::<f64>() / nf,
            max_gross_leverage: gross_lev.iter().copied().fold(0.0_f64, f64::max),
            mean_net_exposure: net_exp.iter().sum::<f64>() / nf,
            mean_long_exposure: long_exp.iter().sum::<f64>() / nf,
            mean_short_exposure: short_exp.iter().sum::<f64>() / nf,
            long_exposure_series: long_exp,
            short_exposure_series: short_exp,
            net_exposure_series: net_exp,
            gross_leverage_series: gross_lev,
            annualized_turnover: mean_turnover * input.periods_per_year,
            gross_pnl_cash,
            linear_spread_fee_cash: raw_linear_cash,
            sqrt_impact_cash: raw_impact_cash,
            borrow_carry_cash: raw_carry_cash,
            net_pnl_cash,
            annualized_cost_drag_bps: (gross_stats.cagr - net_stats.cagr) * 10_000.0,
            friction_retention_pct,
            estimated_capacity_usd,
        };

        let mut asset_attribution: Vec<AssetAttributionRow> = (0..n_assets)
            .map(|i| {
                let act = asset_active_cnt[i];
                let gr = if raw_gross_cash.abs() > 1e-9 {
                    asset_gross_cash[i] * gross_scale
                } else {
                    asset_gross_cash[i]
                };
                let cost = asset_cost_cash[i];
                AssetAttributionRow {
                    symbol: input.symbols[i].clone(),
                    mean_weight_pct: (asset_w_sum[i] / nf) * 100.0,
                    mean_abs_weight_pct: (asset_abs_w_sum[i] / nf) * 100.0,
                    long_share_pct: if act > 0 {
                        (asset_long_cnt[i] as f64 / act as f64) * 100.0
                    } else {
                        0.0
                    },
                    annualized_turnover: (asset_turnover_sum[i] / nf) * input.periods_per_year,
                    gross_pnl_cash: gr,
                    cost_drag_cash: cost,
                    net_pnl_cash: gr - cost,
                    hit_rate_pct: if act > 0 {
                        (asset_hit_cnt[i] as f64 / act as f64) * 100.0
                    } else {
                        0.0
                    },
                }
            })
            .collect();
        asset_attribution.sort_by(|a, b| b.net_pnl_cash.total_cmp(&a.net_pnl_cash));

        let top_drawdowns = extract_top_drawdown_episodes(&net_equity_curve, &equity_labels, 5);
        let (monthly_returns, monthly_win_rates_pct, yearly_returns) = aggregate_calendar_returns(
            period_timestamps,
            input.net_returns,
            input.gross_returns,
            input.benchmark.map(|(_, bm)| bm),
        );

        // Adaptive rolling window: 126 bars (6 months daily) when sample >= 180, else ~1/3 of sample
        let rolling_window = if n_periods >= 252 {
            126
        } else if n_periods >= 60 {
            (n_periods / 3).max(20)
        } else {
            (n_periods / 3).max(3)
        };
        let rolling_labels = if n_periods >= rolling_window {
            period_labels[rolling_window - 1..].to_vec()
        } else {
            Vec::new()
        };
        let (rolling_sharpe, rolling_volatility_pct) = compute_rolling_sharpe_and_vol(
            input.net_returns,
            rolling_window,
            input.periods_per_year,
        );
        let (rolling_benchmark_sharpe, rolling_benchmark_volatility_pct, rolling_beta) =
            if let Some((_, bm_rets)) = input.benchmark {
                let (bsr, bvol) =
                    compute_rolling_sharpe_and_vol(bm_rets, rolling_window, input.periods_per_year);
                let rbeta = compute_rolling_beta(input.net_returns, bm_rets, rolling_window);
                (Some(bsr), Some(bvol), Some(rbeta))
            } else {
                (None, None, None)
            };

        let distribution = build_return_distribution(input.net_returns, &net_stats, 24);

        Ok(Self {
            equity_labels,
            period_labels,
            net_equity_curve,
            gross_equity_curve,
            benchmark_equity_curve,
            net_drawdown_pct,
            benchmark_drawdown_pct,
            net_stats,
            gross_stats,
            benchmark_stats,
            relative_stats,
            friction,
            asset_attribution,
            top_drawdowns,
            monthly_returns,
            monthly_win_rates_pct,
            yearly_returns,
            rolling_window,
            rolling_labels,
            rolling_sharpe,
            rolling_benchmark_sharpe,
            rolling_volatility_pct,
            rolling_benchmark_volatility_pct,
            rolling_beta,
            distribution,
        })
    }
}

fn compound_equity(initial: f64, returns: &[f64]) -> Vec<f64> {
    let mut out = Vec::with_capacity(returns.len() + 1);
    let mut eq = initial;
    out.push(eq);
    for &r in returns {
        eq = (eq * (1.0 + r)).max(1e-9);
        out.push(eq);
    }
    out
}

fn underwater_pct(equity: &[f64]) -> Vec<f64> {
    let mut peak = 0.0_f64;
    let mut out = Vec::with_capacity(equity.len());
    for &eq in equity {
        peak = peak.max(eq);
        if peak > 1e-12 {
            out.push(-((peak - eq).max(0.0) / peak) * 100.0);
        } else {
            out.push(0.0);
        }
    }
    out
}

fn compute_column_stats(
    label: &str,
    returns: &[f64],
    timestamps: &[UnixNanos],
    active_mask: &[bool],
    periods_per_year: f64,
    rf_period: f64,
) -> PerformanceColumnStats {
    let n = returns.len();
    let nf = n.max(1) as f64;
    let mean_r = returns.iter().sum::<f64>() / nf;
    let excess_mean = mean_r - rf_period;

    let mut m2 = 0.0_f64;
    let mut m3 = 0.0_f64;
    let mut m4 = 0.0_f64;
    let mut downside_sq = 0.0_f64;
    let mut gains = 0.0_f64;
    let mut losses = 0.0_f64;
    let mut gross_pos = 0.0_f64;
    let mut gross_neg = 0.0_f64;
    let mut wins = 0_usize;
    let mut loss_cnt = 0_usize;
    let mut best_r = f64::NEG_INFINITY;
    let mut worst_r = f64::INFINITY;
    let mut cur_win_streak = 0_usize;
    let mut cur_loss_streak = 0_usize;
    let mut max_win_streak = 0_usize;
    let mut max_loss_streak = 0_usize;

    let mut eq = 1.0_f64;
    let mut peak = 1.0_f64;
    let mut max_dd_frac = 0.0_f64;
    let mut dd_sq_sum = 0.0_f64;
    let mut underwater_depths_pct = Vec::with_capacity(n);
    let mut cur_dd_dur = 0_usize;
    let mut max_dd_dur = 0_usize;

    for &r in returns {
        let d = r - mean_r;
        let d2 = d * d;
        m2 += d2;
        m3 += d2 * d;
        m4 += d2 * d2;
        best_r = best_r.max(r);
        worst_r = worst_r.min(r);

        let ex = r - rf_period;
        if ex >= 0.0 {
            gains += ex;
        } else {
            losses -= ex;
            downside_sq += ex * ex;
        }
        if r > 0.0 {
            wins += 1;
            gross_pos += r;
            cur_win_streak += 1;
            cur_loss_streak = 0;
            max_win_streak = max_win_streak.max(cur_win_streak);
        } else if r < 0.0 {
            loss_cnt += 1;
            gross_neg -= r;
            cur_loss_streak += 1;
            cur_win_streak = 0;
            max_loss_streak = max_loss_streak.max(cur_loss_streak);
        } else {
            cur_win_streak = 0;
            cur_loss_streak = 0;
        }

        eq = (eq * (1.0 + r)).max(1e-12);
        if eq >= peak {
            peak = eq;
            cur_dd_dur = 0;
        } else {
            cur_dd_dur += 1;
            max_dd_dur = max_dd_dur.max(cur_dd_dur);
        }
        let dd_frac = ((peak - eq) / peak).max(0.0);
        let dd_pct = dd_frac * 100.0;
        max_dd_frac = max_dd_frac.max(dd_frac);
        dd_sq_sum += dd_pct * dd_pct;
        if dd_pct > 1e-9 {
            underwater_depths_pct.push(dd_pct);
        }
    }

    let var_sample = if n > 1 { m2 / ((n - 1) as f64) } else { 0.0 };
    let std_r = libm::sqrt(var_sample.max(0.0));
    let ann_sqrt = libm::sqrt(periods_per_year);
    let cumulative_return = eq - 1.0;
    let cagr = libm::pow(eq, periods_per_year / nf) - 1.0;
    let annualized_arithmetic_return = mean_r * periods_per_year;
    let annualized_volatility = std_r * ann_sqrt;
    let downside_std = libm::sqrt(downside_sq / nf);
    let downside_deviation = downside_std * ann_sqrt;

    let sharpe_ratio = if std_r > 1e-15 {
        (excess_mean / std_r) * ann_sqrt
    } else {
        0.0
    };
    let sortino_ratio = if downside_std > 1e-15 {
        (excess_mean / downside_std) * ann_sqrt
    } else if excess_mean > 0.0 {
        99.0
    } else {
        0.0
    };

    // Lag-1 autocorrelation & Lo (2002) / QuantStats Smart Sharpe penalty
    let autocorr_lag1 = if n > 2 && m2 > 1e-18 {
        let mut num = 0.0_f64;
        for t in 1..n {
            num += (returns[t - 1] - mean_r) * (returns[t] - mean_r);
        }
        (num / m2).clamp(-0.98, 0.98)
    } else {
        0.0
    };
    let rho = autocorr_lag1;
    let smart_penalty = if rho.abs() < 1e-9 || n < 3 {
        1.0
    } else {
        let mut sum_corr = 0.0_f64;
        let mut rho_k = rho;
        let cap_k = (n - 1).min(60);
        for k in 1..=cap_k {
            sum_corr += (((n - k) as f64) / nf) * rho_k;
            rho_k *= rho;
            if rho_k.abs() < 1e-9 {
                break;
            }
        }
        libm::sqrt((1.0 + 2.0 * sum_corr).max(0.25)).max(1.0)
    };
    let smart_sharpe_ratio = sharpe_ratio / smart_penalty;
    let smart_sortino_ratio = sortino_ratio / smart_penalty;

    let pop_std = libm::sqrt((m2 / nf).max(1e-24));
    let skewness = (m3 / nf) / (pop_std * pop_std * pop_std);
    let excess_kurtosis = (m4 / nf) / (pop_std * pop_std * pop_std * pop_std) - 3.0;

    let per_step_sr = sharpe_ratio / ann_sqrt;
    let psr = probabilistic_sharpe_ratio(
        per_step_sr,
        0.0,
        n.max(4),
        skewness,
        (excess_kurtosis + 3.0).max(1.5),
    )
    .or_else(|_| probabilistic_sharpe_ratio(per_step_sr, 0.0, n.max(4), 0.0, 3.0))
    .unwrap_or(0.5);

    let calmar_ratio = if max_dd_frac > 1e-9 {
        cagr / max_dd_frac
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
    let sum_r: f64 = returns.iter().sum();
    let gain_to_pain_ratio = if gross_neg > 1e-15 {
        sum_r / gross_neg
    } else if sum_r > 0.0 {
        99.0
    } else {
        0.0
    };
    let profit_factor = if gross_neg > 1e-15 {
        gross_pos / gross_neg
    } else if gross_pos > 0.0 {
        99.0
    } else {
        1.0
    };
    let avg_win = if wins > 0 {
        gross_pos / (wins as f64)
    } else {
        0.0
    };
    let avg_loss = if loss_cnt > 0 {
        gross_neg / (loss_cnt as f64)
    } else {
        0.0
    };
    let payoff_ratio = if avg_loss > 1e-15 {
        avg_win / avg_loss
    } else if avg_win > 0.0 {
        99.0
    } else {
        1.0
    };
    let win_rate = (wins as f64) / nf;

    let mut sorted = returns.to_vec();
    sorted.sort_by(f64::total_cmp);
    let q05 = quantile_sorted(&sorted, 0.05);
    let q01 = quantile_sorted(&sorted, 0.01);
    let q95 = quantile_sorted(&sorted, 0.95);
    let tail_ratio = if q05.abs() > 1e-15 {
        q95.abs() / q05.abs()
    } else {
        1.0
    };
    let common_sense_ratio = profit_factor * tail_ratio;
    let cpc_index = profit_factor * win_rate * payoff_ratio;

    let var_95 = (-q05).max(0.0);
    let var_99 = (-q01).max(0.0);
    let cvar_95 = cvar_left_sorted(&sorted, 0.05).max(var_95);
    let cvar_99 = cvar_left_sorted(&sorted, 0.01).max(var_99);
    let z = -2.326_347_874_040_840_8_f64;
    let z2 = z * z;
    let z3 = z2 * z;
    let z_cf = z + (z2 - 1.0) * skewness / 6.0 + (z3 - 3.0 * z) * excess_kurtosis / 24.0
        - (2.0 * z3 - 5.0 * z) * skewness * skewness / 36.0;
    let cf_var_99 = (-(mean_r + z_cf * std_r)).max(0.0);

    let ulcer_index_pct = libm::sqrt(dd_sq_sum / nf);
    let rf_ann = rf_period * periods_per_year;
    let ulcer_performance_index = if ulcer_index_pct > 1e-9 {
        (cagr - rf_ann) / (ulcer_index_pct / 100.0)
    } else {
        0.0
    };
    let avg_drawdown_pct = if underwater_depths_pct.is_empty() {
        0.0
    } else {
        underwater_depths_pct.iter().sum::<f64>() / (underwater_depths_pct.len() as f64)
    };
    let cdar_95_pct = if underwater_depths_pct.is_empty() {
        0.0
    } else {
        let mut dd_sorted = underwater_depths_pct;
        dd_sorted.sort_by(|a, b| b.total_cmp(a)); // descending worst drawdowns first
        let tail_k = ((0.05 * (n as f64)).ceil() as usize).clamp(1, dd_sorted.len());
        dd_sorted[..tail_k].iter().sum::<f64>() / (tail_k as f64)
    };
    let pitfall = if annualized_volatility > 1e-9 {
        (cdar_95_pct / 100.0) / annualized_volatility
    } else {
        1.0
    };
    let serenity_denom = (ulcer_index_pct / 100.0) * pitfall.max(0.1);
    let serenity_index = if serenity_denom > 1e-9 {
        (cagr - rf_ann) / serenity_denom
    } else {
        0.0
    };

    let kelly_fraction = if annualized_volatility > 1e-9 {
        ((annualized_arithmetic_return - rf_ann) / (annualized_volatility * annualized_volatility))
            .clamp(-5.0, 5.0)
    } else {
        0.0
    };

    // Calendar month & year best/worst when real timestamps exist
    let mut month_buckets: BTreeMap<(i32, u32), f64> = BTreeMap::new();
    let mut year_buckets: BTreeMap<i32, f64> = BTreeMap::new();
    for (&ts, &r) in timestamps.iter().zip(returns.iter()) {
        if let Some((y, m, _)) = unix_nanos_to_ymd(ts) {
            let me = month_buckets.entry((y, m)).or_insert(1.0);
            *me *= 1.0 + r;
            let ye = year_buckets.entry(y).or_insert(1.0);
            *ye *= 1.0 + r;
        }
    }
    let (positive_months_pct, best_month_return, worst_month_return) = if month_buckets.is_empty() {
        (None, None, None)
    } else {
        let m_rets: Vec<f64> = month_buckets.values().map(|&g| g - 1.0).collect();
        let pos_m = m_rets.iter().filter(|&&v| v > 0.0).count();
        let bm = m_rets.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let wm = m_rets.iter().copied().fold(f64::INFINITY, f64::min);
        (
            Some((pos_m as f64 / m_rets.len() as f64) * 100.0),
            Some(bm),
            Some(wm),
        )
    };
    let (best_year_return, worst_year_return) = if year_buckets.is_empty() {
        (None, None)
    } else {
        let y_rets: Vec<f64> = year_buckets.values().map(|&g| g - 1.0).collect();
        (
            Some(y_rets.iter().copied().fold(f64::NEG_INFINITY, f64::max)),
            Some(y_rets.iter().copied().fold(f64::INFINITY, f64::min)),
        )
    };

    let active_cnt = active_mask.iter().filter(|&&b| b).count();
    let time_in_market_pct = (active_cnt as f64 / nf) * 100.0;

    PerformanceColumnStats {
        label: label.to_owned(),
        cumulative_return,
        cagr,
        annualized_arithmetic_return,
        mean_period_return: mean_r,
        annualized_volatility,
        downside_deviation,
        sharpe_ratio,
        smart_sharpe_ratio,
        probabilistic_sharpe_ratio: psr,
        sortino_ratio,
        smart_sortino_ratio,
        calmar_ratio,
        omega_ratio,
        gain_to_pain_ratio,
        common_sense_ratio,
        tail_ratio,
        profit_factor,
        payoff_ratio,
        cpc_index,
        win_rate,
        positive_months_pct,
        time_in_market_pct,
        best_period_return: if best_r.is_finite() { best_r } else { 0.0 },
        worst_period_return: if worst_r.is_finite() { worst_r } else { 0.0 },
        best_month_return,
        worst_month_return,
        best_year_return,
        worst_year_return,
        max_consecutive_wins: max_win_streak,
        max_consecutive_losses: max_loss_streak,
        max_drawdown_pct: max_dd_frac * 100.0,
        avg_drawdown_pct,
        max_drawdown_duration_periods: max_dd_dur,
        ulcer_index_pct,
        ulcer_performance_index,
        cdar_95_pct,
        serenity_index,
        skewness,
        excess_kurtosis,
        autocorr_lag1,
        var_95_pct: var_95 * 100.0,
        cvar_95_pct: cvar_95 * 100.0,
        var_99_pct: var_99 * 100.0,
        cvar_99_pct: cvar_99 * 100.0,
        cornish_fisher_var_99_pct: cf_var_99 * 100.0,
        kelly_fraction,
        half_kelly_fraction: 0.5 * kelly_fraction,
    }
}

fn compute_relative_stats(
    benchmark_name: &str,
    strat_rets: &[f64],
    bench_rets: &[f64],
    strat_col: &PerformanceColumnStats,
    bench_col: &PerformanceColumnStats,
    periods_per_year: f64,
    rf_period: f64,
) -> BenchmarkRelativeStats {
    let n = strat_rets.len().min(bench_rets.len());
    let nf = n.max(1) as f64;
    let mp = strat_rets[..n].iter().sum::<f64>() / nf;
    let mb = bench_rets[..n].iter().sum::<f64>() / nf;

    let mut cov = 0.0_f64;
    let mut vp = 0.0_f64;
    let mut vb = 0.0_f64;
    let mut active_diffs = Vec::with_capacity(n);

    let mut up_p = Vec::new();
    let mut up_b = Vec::new();
    let mut dn_p = Vec::new();
    let mut dn_b = Vec::new();

    for i in 0..n {
        let rp = strat_rets[i];
        let rb = bench_rets[i];
        let dp = rp - mp;
        let db = rb - mb;
        cov += dp * db;
        vp += dp * dp;
        vb += db * db;
        active_diffs.push(rp - rb);
        if rb > 0.0 {
            up_p.push(rp);
            up_b.push(rb);
        } else if rb < 0.0 {
            dn_p.push(rp);
            dn_b.push(rb);
        }
    }

    let beta = if vb > 1e-18 { cov / vb } else { 0.0 };
    let correlation = if vp * vb > 1e-24 {
        (cov / libm::sqrt(vp * vb)).clamp(-1.0, 1.0)
    } else {
        0.0
    };
    let r_squared = correlation * correlation;
    let alpha_annualized = ((mp - rf_period) - beta * (mb - rf_period)) * periods_per_year;

    let mean_act = active_diffs.iter().sum::<f64>() / nf;
    let var_act = if n > 1 {
        active_diffs
            .iter()
            .map(|&a| (a - mean_act) * (a - mean_act))
            .sum::<f64>()
            / ((n - 1) as f64)
    } else {
        0.0
    };
    let sd_act = libm::sqrt(var_act.max(0.0));
    let tracking_error_annualized = sd_act * libm::sqrt(periods_per_year);
    let information_ratio = if sd_act > 1e-15 {
        (mean_act / sd_act) * libm::sqrt(periods_per_year)
    } else {
        0.0
    };

    let upside_beta = conditional_beta(&up_p, &up_b);
    let downside_beta = conditional_beta(&dn_p, &dn_b);
    let upside_capture_pct = capture_ratio_pct(&up_p, &up_b, periods_per_year);
    let downside_capture_pct = capture_ratio_pct(&dn_p, &dn_b, periods_per_year);

    BenchmarkRelativeStats {
        benchmark_name: benchmark_name.to_owned(),
        alpha_annualized,
        beta,
        upside_beta,
        downside_beta,
        upside_capture_pct,
        downside_capture_pct,
        correlation,
        r_squared,
        active_return_annualized: strat_col.cagr - bench_col.cagr,
        tracking_error_annualized,
        information_ratio,
    }
}

fn conditional_beta(rp: &[f64], rb: &[f64]) -> f64 {
    let n = rp.len().min(rb.len());
    if n < 3 {
        return 0.0;
    }
    let nf = n as f64;
    let mp = rp.iter().sum::<f64>() / nf;
    let mb = rb.iter().sum::<f64>() / nf;
    let mut cov = 0.0_f64;
    let mut vb = 0.0_f64;
    for i in 0..n {
        cov += (rp[i] - mp) * (rb[i] - mb);
        vb += (rb[i] - mb) * (rb[i] - mb);
    }
    if vb > 1e-18 { cov / vb } else { 0.0 }
}

fn capture_ratio_pct(rp: &[f64], rb: &[f64], periods_per_year: f64) -> f64 {
    let n = rp.len().min(rb.len());
    if n == 0 {
        return 0.0;
    }
    let nf = n as f64;
    let gp: f64 = rp
        .iter()
        .fold(1.0_f64, |acc, &r| (acc * (1.0 + r)).max(1e-9));
    let gb: f64 = rb
        .iter()
        .fold(1.0_f64, |acc, &r| (acc * (1.0 + r)).max(1e-9));
    let ann_p = libm::pow(gp, periods_per_year / nf) - 1.0;
    let ann_b = libm::pow(gb, periods_per_year / nf) - 1.0;
    if ann_b.abs() > 1e-6 {
        (ann_p / ann_b) * 100.0
    } else {
        let sum_b: f64 = rb.iter().sum();
        if sum_b.abs() > 1e-12 {
            (rp.iter().sum::<f64>() / sum_b) * 100.0
        } else {
            100.0
        }
    }
}

fn extract_top_drawdown_episodes(
    equity: &[f64],
    labels: &[String],
    top_k: usize,
) -> Vec<DrawdownEpisode> {
    if equity.len() < 2 {
        return Vec::new();
    }
    let mut episodes = Vec::new();
    let mut peak_val = equity[0];
    let mut peak_idx = 0_usize;
    let mut in_dd = false;
    let mut valley_val = equity[0];
    let mut valley_idx = 0_usize;

    for (idx, &eq) in equity.iter().enumerate().skip(1) {
        if eq >= peak_val {
            if in_dd {
                let depth_pct = ((peak_val - valley_val) / peak_val.max(1e-12)) * 100.0;
                if depth_pct > 0.01 {
                    episodes.push(DrawdownEpisode {
                        rank: 0,
                        peak_index: peak_idx,
                        valley_index: valley_idx,
                        recovery_index: Some(idx),
                        peak_label: labels.get(peak_idx).cloned().unwrap_or_default(),
                        valley_label: labels.get(valley_idx).cloned().unwrap_or_default(),
                        recovery_label: labels.get(idx).cloned().unwrap_or_default(),
                        depth_pct,
                        decline_periods: valley_idx.saturating_sub(peak_idx),
                        recovery_periods: Some(idx.saturating_sub(valley_idx)),
                        total_periods: idx.saturating_sub(peak_idx),
                    });
                }
                in_dd = false;
            }
            peak_val = eq;
            peak_idx = idx;
            valley_val = eq;
            valley_idx = idx;
        } else {
            if !in_dd {
                in_dd = true;
                valley_val = eq;
                valley_idx = idx;
            } else if eq < valley_val {
                valley_val = eq;
                valley_idx = idx;
            }
        }
    }

    if in_dd {
        let last_idx = equity.len() - 1;
        let depth_pct = ((peak_val - valley_val) / peak_val.max(1e-12)) * 100.0;
        if depth_pct > 0.01 {
            episodes.push(DrawdownEpisode {
                rank: 0,
                peak_index: peak_idx,
                valley_index: valley_idx,
                recovery_index: None,
                peak_label: labels.get(peak_idx).cloned().unwrap_or_default(),
                valley_label: labels.get(valley_idx).cloned().unwrap_or_default(),
                recovery_label: String::from("Ongoing"),
                depth_pct,
                decline_periods: valley_idx.saturating_sub(peak_idx),
                recovery_periods: None,
                total_periods: last_idx.saturating_sub(peak_idx),
            });
        }
    }

    episodes.sort_by(|a, b| b.depth_pct.total_cmp(&a.depth_pct));
    episodes.truncate(top_k);
    for (r, ep) in episodes.iter_mut().enumerate() {
        ep.rank = r + 1;
    }
    episodes
}

fn aggregate_calendar_returns(
    timestamps: &[UnixNanos],
    net_returns: &[f64],
    gross_returns: &[f64],
    benchmark_returns: Option<&[f64]>,
) -> (
    Vec<MonthlyReturnRow>,
    [Option<f64>; 12],
    Vec<YearlyReturnBar>,
) {
    let mut month_net: BTreeMap<(i32, usize), f64> = BTreeMap::new();
    let mut year_net: BTreeMap<i32, f64> = BTreeMap::new();
    let mut year_gross: BTreeMap<i32, f64> = BTreeMap::new();
    let mut year_bench: BTreeMap<i32, f64> = BTreeMap::new();

    for i in 0..timestamps.len().min(net_returns.len()) {
        if let Some((y, m, _)) = unix_nanos_to_ymd(timestamps[i]) {
            let m_idx = (m.saturating_sub(1) as usize).min(11);
            *month_net.entry((y, m_idx)).or_insert(1.0) *= 1.0 + net_returns[i];
            *year_net.entry(y).or_insert(1.0) *= 1.0 + net_returns[i];
            *year_gross.entry(y).or_insert(1.0) *= 1.0 + gross_returns[i];
            if let Some(bm) = benchmark_returns {
                *year_bench.entry(y).or_insert(1.0) *= 1.0 + bm[i];
            }
        }
    }

    if year_net.is_empty() {
        return (Vec::new(), [None; 12], Vec::new());
    }

    let mut monthly_rows = Vec::with_capacity(year_net.len());
    let mut month_pos = [0_usize; 12];
    let mut month_tot = [0_usize; 12];

    for (&year, &yn) in &year_net {
        let mut months_pct = [None; 12];
        for m_idx in 0..12 {
            if let Some(&factor) = month_net.get(&(year, m_idx)) {
                let pct = (factor - 1.0) * 100.0;
                months_pct[m_idx] = Some(pct);
                month_tot[m_idx] += 1;
                if pct > 0.0 {
                    month_pos[m_idx] += 1;
                }
            }
        }
        monthly_rows.push(MonthlyReturnRow {
            year,
            months_pct,
            ytd_pct: (yn - 1.0) * 100.0,
        });
    }

    let mut win_rates = [None; 12];
    for m_idx in 0..12 {
        if month_tot[m_idx] > 0 {
            win_rates[m_idx] = Some((month_pos[m_idx] as f64 / month_tot[m_idx] as f64) * 100.0);
        }
    }

    let yearly_bars = year_net
        .iter()
        .map(|(&year, &yn)| YearlyReturnBar {
            year,
            net_pct: (yn - 1.0) * 100.0,
            gross_pct: (year_gross.get(&year).copied().unwrap_or(1.0) - 1.0) * 100.0,
            benchmark_pct: benchmark_returns
                .map(|_| (year_bench.get(&year).copied().unwrap_or(1.0) - 1.0) * 100.0),
        })
        .collect();

    (monthly_rows, win_rates, yearly_bars)
}

fn compute_rolling_sharpe_and_vol(
    returns: &[f64],
    window: usize,
    periods_per_year: f64,
) -> (Vec<f64>, Vec<f64>) {
    if window < 2 || returns.len() < window {
        return (Vec::new(), Vec::new());
    }
    let wf = window as f64;
    let ann = libm::sqrt(periods_per_year);
    let mut sr_out = Vec::with_capacity(returns.len() - window + 1);
    let mut vol_out = Vec::with_capacity(returns.len() - window + 1);
    for slice in returns.windows(window) {
        let m = slice.iter().sum::<f64>() / wf;
        let v = slice.iter().map(|&r| (r - m) * (r - m)).sum::<f64>() / ((window - 1) as f64);
        let sd = libm::sqrt(v.max(0.0));
        sr_out.push(if sd > 1e-15 { (m / sd) * ann } else { 0.0 });
        vol_out.push(sd * ann * 100.0);
    }
    (sr_out, vol_out)
}

fn compute_rolling_beta(strat: &[f64], bench: &[f64], window: usize) -> Vec<f64> {
    let n = strat.len().min(bench.len());
    if window < 2 || n < window {
        return Vec::new();
    }
    let wf = window as f64;
    let mut out = Vec::with_capacity(n - window + 1);
    for start in 0..=(n - window) {
        let sp = &strat[start..start + window];
        let sb = &bench[start..start + window];
        let mp = sp.iter().sum::<f64>() / wf;
        let mb = sb.iter().sum::<f64>() / wf;
        let mut cov = 0.0_f64;
        let mut vb = 0.0_f64;
        for k in 0..window {
            cov += (sp[k] - mp) * (sb[k] - mb);
            vb += (sb[k] - mb) * (sb[k] - mb);
        }
        out.push(if vb > 1e-18 { cov / vb } else { 0.0 });
    }
    out
}

fn build_return_distribution(
    returns: &[f64],
    col: &PerformanceColumnStats,
    n_bins: usize,
) -> ReturnDistributionStats {
    let bins = n_bins.max(8);
    let pct_rets: Vec<f64> = returns.iter().map(|&r| r * 100.0).collect();
    let mean_pct = col.mean_period_return * 100.0;
    let mut var_pct = 0.0_f64;
    for &rp in &pct_rets {
        var_pct += (rp - mean_pct) * (rp - mean_pct);
    }
    let sd_pct = if pct_rets.len() > 1 {
        libm::sqrt((var_pct / ((pct_rets.len() - 1) as f64)).max(1e-12))
    } else {
        0.5
    };

    let min_p = pct_rets
        .iter()
        .copied()
        .fold(mean_pct - 3.0 * sd_pct, f64::min)
        .min(-col.cornish_fisher_var_99_pct * 1.05);
    let max_p = pct_rets
        .iter()
        .copied()
        .fold(mean_pct + 3.0 * sd_pct, f64::max);
    let span = (max_p - min_p).max(1e-4);
    let bin_w = span / (bins as f64);

    let mut counts = vec![0.0_f64; bins];
    for &rp in &pct_rets {
        let idx = (((rp - min_p) / bin_w).floor() as isize).clamp(0, (bins - 1) as isize) as usize;
        counts[idx] += 1.0;
    }

    let nf = pct_rets.len() as f64;
    let inv_sqrt_2pi = 0.398_942_280_401_432_7_f64;
    let mut centers = Vec::with_capacity(bins);
    let mut normal_counts = Vec::with_capacity(bins);
    for b in 0..bins {
        let c = min_p + (b as f64 + 0.5) * bin_w;
        centers.push(c);
        let z = (c - mean_pct) / sd_pct.max(1e-6);
        let pdf = (inv_sqrt_2pi / sd_pct.max(1e-6)) * libm::exp(-0.5 * z * z);
        normal_counts.push(nf * bin_w * pdf);
    }

    ReturnDistributionStats {
        bin_centers_pct: centers,
        empirical_counts: counts,
        normal_fit_counts: normal_counts,
        var_95_line_pct: -col.var_95_pct,
        cvar_99_line_pct: -col.cvar_99_pct,
        cf_var_99_line_pct: -col.cornish_fisher_var_99_pct,
    }
}

fn quantile_sorted(sorted: &[f64], q: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let last = (sorted.len() - 1) as f64;
    let pos = (q.clamp(0.0, 1.0) * last).clamp(0.0, last);
    let lo = libm::floor(pos) as usize;
    let hi = (lo + 1).min(sorted.len() - 1);
    let frac = pos - (lo as f64);
    sorted[lo] * (1.0 - frac) + sorted[hi] * frac
}

fn cvar_left_sorted(sorted: &[f64], alpha: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let tail_mass = (alpha.clamp(1e-6, 1.0) * (sorted.len() as f64)).max(1.0);
    let full = (libm::floor(tail_mass) as usize).min(sorted.len());
    let rem = tail_mass - (full as f64);
    let mut sum: f64 = sorted[..full].iter().sum();
    if rem > 0.0 && full < sorted.len() {
        sum += rem * sorted[full];
    }
    (-(sum / tail_mass)).max(0.0)
}

// ============================================================================
// Event-Driven L3 Intraday Strategy & Market-Making Tearsheet Analytics
// ============================================================================

/// Chronological fill record supplied to [`L3TearsheetStats::compute`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct L3FillRecord {
    /// Exchange match timestamp.
    pub timestamp_ns: UnixNanos,
    /// Client order ID.
    pub client_order_id: u64,
    /// Executed side (`Buy` or `Sell`).
    pub side: Side,
    /// `true` when executed passively as Maker, `false` when crossing as Taker.
    pub is_maker: bool,
    /// Fill price in quote currency.
    pub fill_price: f64,
    /// Exchange BBO midpoint at fill instant in quote currency.
    pub mid_at_fill: f64,
    /// Exchange BBO midpoint shortly after fill (`+horizon`) for adverse-selection markout.
    pub mid_after_horizon: f64,
    /// Executed quantity in lots (`> 0`).
    pub qty_lots: i64,
    /// Signed fee paid (`< 0` = maker rebate earned, `> 0` = taker fee paid) in quote currency.
    pub fee_cash: f64,
}

/// Formatted fill-blotter row with post-trade inventory, spread capture, and running PnL.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct L3BlotterRow {
    /// Formatted intraday timestamp.
    pub time_label: String,
    /// Client order identifier.
    pub client_order_id: u64,
    /// `"Buy"` or `"Sell"`.
    pub side: String,
    /// `"Maker"` or `"Taker"`.
    pub liquidity: String,
    /// Executed price.
    pub fill_price: f64,
    /// Midpoint at match time.
    pub mid_at_fill: f64,
    /// Instantaneous spread capture (`bps`, positive = filled better than mid).
    pub spread_capture_bps: f64,
    /// Post-fill adverse-selection markout (`bps`).
    pub markout_bps: f64,
    /// Filled lots.
    pub qty_lots: i64,
    /// Post-fill signed inventory (`lots`).
    pub post_inventory_lots: i64,
    /// Net maker rebate (`> 0`) or taker fee (`< 0`) in quote currency (`$`).
    pub rebate_or_fee_cash: f64,
    /// Running cumulative net MTM PnL (`$`).
    pub cumulative_net_pnl_cash: f64,
}

/// Complete decomposed PnL, FIFO round-trip trade statistics, and fill blotter for L3 replays.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct L3TearsheetStats {
    /// Step time labels across the PnL & inventory trajectories.
    pub step_labels: Vec<String>,
    /// Cumulative net MTM PnL series (`Spread Capture + Inventory Drift + Net Rebates/Fees`, `$`).
    pub cumulative_net_pnl: Vec<f64>,
    /// Cumulative instantaneous spread-capture edge series (`$`).
    pub cumulative_spread_capture: Vec<f64>,
    /// Cumulative inventory mark-to-mid drift PnL series (`$`).
    pub cumulative_inventory_pnl: Vec<f64>,
    /// Cumulative net maker rebate / taker fee PnL series (`$`, positive = net rebate income).
    pub cumulative_rebate_fee_pnl: Vec<f64>,
    /// Intraday underwater drawdown trajectory in quote currency (`$`, `<= 0`).
    pub underwater_drawdown_cash: Vec<f64>,
    /// Ending spread-capture edge (`$`).
    pub total_spread_capture_cash: f64,
    /// Ending inventory mark-to-mid drift (`$`).
    pub total_inventory_pnl_cash: f64,
    /// Ending net maker rebate minus taker fee (`$`).
    pub total_rebate_fee_cash: f64,
    /// Ending net MTM PnL (`$`).
    pub total_net_pnl_cash: f64,
    /// Peak-to-trough intraday dollar drawdown (`$`, `>= 0`).
    pub max_drawdown_cash: f64,
    /// Fill-step Sharpe ratio (`mean(dPnL) / std(dPnL) * sqrt(N_steps)`).
    pub step_sharpe_ratio: f64,
    /// Volume-weighted instantaneous spread capture (`bps`).
    pub mean_spread_capture_bps: f64,
    /// Volume-weighted post-fill markout (`bps`).
    pub mean_markout_bps: f64,
    /// Realized net PnL per unit of traded notional (`bps`).
    pub net_margin_bps_of_notional: f64,
    /// Total gross lots traded across all fills.
    pub gross_traded_lots: i64,
    /// Total gross dollar notional traded (`$`).
    pub gross_traded_notional: f64,
    /// Order-to-Trade Ratio (`orders_submitted / max(1, fills)`).
    pub order_to_trade_ratio: f64,
    /// Peak absolute inventory excursion (`lots`).
    pub peak_abs_inventory_lots: i64,
    /// Average absolute inventory across fill steps (`lots`).
    pub mean_abs_inventory_lots: f64,
    /// Closed FIFO round-trip trade count.
    pub round_trips: usize,
    /// Round-trip win rate (`[0, 1]`).
    pub round_trip_win_rate: f64,
    /// Mean winning round-trip gross PnL (`$`).
    pub avg_win_cash: f64,
    /// Mean losing round-trip gross loss magnitude (`$`, `>= 0`).
    pub avg_loss_cash: f64,
    /// Round-trip payoff ratio (`avg_win / avg_loss`).
    pub payoff_ratio: f64,
    /// Round-trip profit factor (`gross_wins / gross_losses`).
    pub profit_factor: f64,
    /// Longest winning round-trip streak.
    pub max_consecutive_wins: usize,
    /// Longest losing round-trip streak.
    pub max_consecutive_losses: usize,
    /// Chronological execution fill blotter.
    pub blotter: Vec<L3BlotterRow>,
}

impl L3TearsheetStats {
    /// Decomposes chronological L3 `fills` and `terminal_mid` into exact additive
    /// `Spread Capture + Inventory Drift + Net Rebate/Fee = Net Total PnL`, FIFO round-trip
    /// trade statistics, and a chronological fill blotter.
    #[must_use]
    pub fn compute(
        origin_ns: UnixNanos,
        terminal_ns: UnixNanos,
        initial_mid: f64,
        terminal_mid: f64,
        orders_submitted: u64,
        fills: &[L3FillRecord],
    ) -> Self {
        let mut step_labels = Vec::with_capacity(fills.len() + 2);
        let mut cum_net = Vec::with_capacity(fills.len() + 2);
        let mut cum_spread = Vec::with_capacity(fills.len() + 2);
        let mut cum_inv = Vec::with_capacity(fills.len() + 2);
        let mut cum_fee = Vec::with_capacity(fills.len() + 2);
        let mut blotter = Vec::with_capacity(fills.len());

        step_labels.push(format_intraday_time(origin_ns, origin_ns));
        cum_net.push(0.0);
        cum_spread.push(0.0);
        cum_inv.push(0.0);
        cum_fee.push(0.0);

        let mut spread_cash = 0.0_f64;
        let mut inv_cash = 0.0_f64;
        let mut rebate_fee_cash = 0.0_f64;
        let mut inv_lots = 0_i64;
        let mut prev_mid = initial_mid;

        let mut gross_lots = 0_i64;
        let mut gross_notional = 0.0_f64;
        let mut weighted_capture_bps = 0.0_f64;
        let mut weighted_markout_bps = 0.0_f64;
        let mut peak_abs_inv = 0_i64;
        let mut sum_abs_inv = 0.0_f64;

        // FIFO open lot queue `(signed_lots_dir: +1 buy / -1 sell, entry_price, remaining_lots)`
        let mut fifo_open: std::collections::VecDeque<(i64, f64, i64)> =
            std::collections::VecDeque::new();
        let mut rt_pnls: Vec<f64> = Vec::new();

        for f in fills {
            let qty_f = f.qty_lots.max(0) as f64;
            let sign = f.side.sign() as f64;

            // 1. Mark existing inventory from prev_mid -> f.mid_at_fill
            inv_cash += (inv_lots as f64) * (f.mid_at_fill - prev_mid);
            // 2. Instantaneous spread capture on this fill relative to f.mid_at_fill
            let fill_edge_cash = sign * (f.mid_at_fill - f.fill_price) * qty_f;
            spread_cash += fill_edge_cash;
            // 3. Maker rebate (-fee_cash > 0) or Taker fee (-fee_cash < 0)
            let net_rebate = -f.fee_cash;
            rebate_fee_cash += net_rebate;

            inv_lots += f.side.sign() * f.qty_lots;
            prev_mid = f.mid_at_fill;

            let net_now = spread_cash + inv_cash + rebate_fee_cash;
            let notional = f.fill_price * qty_f;
            gross_lots += f.qty_lots;
            gross_notional += notional;
            peak_abs_inv = peak_abs_inv.max(inv_lots.abs());
            sum_abs_inv += inv_lots.abs() as f64;

            let mid_denom = f.mid_at_fill.max(1e-9);
            let cap_bps = sign * ((f.mid_at_fill - f.fill_price) / mid_denom) * 10_000.0;
            let mk_bps = sign * ((f.mid_after_horizon - f.fill_price) / mid_denom) * 10_000.0;
            weighted_capture_bps += cap_bps * notional;
            weighted_markout_bps += mk_bps * notional;

            // FIFO round-trip matching
            let dir = f.side.sign();
            let mut rem = f.qty_lots;
            while rem > 0 {
                let Some(&(open_dir, open_px, _)) = fifo_open.front() else {
                    break;
                };
                if open_dir == dir {
                    break;
                }
                if let Some(front) = fifo_open.front_mut() {
                    let matched = rem.min(front.2);
                    let rt_pnl = (open_dir as f64) * (f.fill_price - open_px) * (matched as f64);
                    rt_pnls.push(rt_pnl);
                    front.2 -= matched;
                    rem -= matched;
                    if front.2 == 0 {
                        let _ = fifo_open.pop_front();
                    }
                }
            }
            if rem > 0 {
                fifo_open.push_back((dir, f.fill_price, rem));
            }

            let t_lbl = format_intraday_time(f.timestamp_ns, origin_ns);
            step_labels.push(t_lbl.clone());
            cum_spread.push(spread_cash);
            cum_inv.push(inv_cash);
            cum_fee.push(rebate_fee_cash);
            cum_net.push(net_now);

            blotter.push(L3BlotterRow {
                time_label: t_lbl,
                client_order_id: f.client_order_id,
                side: match f.side {
                    Side::Buy => String::from("Buy"),
                    Side::Sell => String::from("Sell"),
                },
                liquidity: if f.is_maker {
                    String::from("Maker")
                } else {
                    String::from("Taker")
                },
                fill_price: f.fill_price,
                mid_at_fill: f.mid_at_fill,
                spread_capture_bps: cap_bps,
                markout_bps: mk_bps,
                qty_lots: f.qty_lots,
                post_inventory_lots: inv_lots,
                rebate_or_fee_cash: net_rebate,
                cumulative_net_pnl_cash: net_now,
            });
        }

        // Mark remaining ending inventory to terminal_mid so net total matches terminal MTM PnL!
        if (terminal_mid - prev_mid).abs() > 1e-12 || cum_net.len() == 1 {
            inv_cash += (inv_lots as f64) * (terminal_mid - prev_mid);
            let final_net = spread_cash + inv_cash + rebate_fee_cash;
            step_labels.push(format_intraday_time(terminal_ns, origin_ns));
            cum_spread.push(spread_cash);
            cum_inv.push(inv_cash);
            cum_fee.push(rebate_fee_cash);
            cum_net.push(final_net);
        }

        let mut peak_pnl = 0.0_f64;
        let mut max_dd_cash = 0.0_f64;
        let mut uw_cash = Vec::with_capacity(cum_net.len());
        for &p in &cum_net {
            peak_pnl = peak_pnl.max(p);
            let dd = (peak_pnl - p).max(0.0);
            max_dd_cash = max_dd_cash.max(dd);
            uw_cash.push(-dd);
        }

        let mut dpnl = Vec::with_capacity(cum_net.len().saturating_sub(1));
        for w in cum_net.windows(2) {
            dpnl.push(w[1] - w[0]);
        }
        let step_sharpe_ratio = if dpnl.len() >= 3 {
            let nf = dpnl.len() as f64;
            let m = dpnl.iter().sum::<f64>() / nf;
            let v = dpnl.iter().map(|&d| (d - m) * (d - m)).sum::<f64>() / (nf - 1.0);
            let sd = libm::sqrt(v.max(0.0));
            if sd > 1e-12 {
                (m / sd) * libm::sqrt(nf)
            } else {
                0.0
            }
        } else {
            0.0
        };

        let mut rt_wins = 0_usize;
        let mut rt_losses = 0_usize;
        let mut win_sum = 0.0_f64;
        let mut loss_sum = 0.0_f64;
        let mut cur_w = 0_usize;
        let mut cur_l = 0_usize;
        let mut max_w = 0_usize;
        let mut max_l = 0_usize;
        for &pnl in &rt_pnls {
            if pnl >= 0.0 {
                rt_wins += 1;
                win_sum += pnl;
                cur_w += 1;
                cur_l = 0;
                max_w = max_w.max(cur_w);
            } else {
                rt_losses += 1;
                loss_sum -= pnl;
                cur_l += 1;
                cur_w = 0;
                max_l = max_l.max(cur_l);
            }
        }
        let round_trips = rt_pnls.len();
        let round_trip_win_rate = if round_trips > 0 {
            (rt_wins as f64) / (round_trips as f64)
        } else {
            0.0
        };
        let avg_win_cash = if rt_wins > 0 {
            win_sum / (rt_wins as f64)
        } else {
            0.0
        };
        let avg_loss_cash = if rt_losses > 0 {
            loss_sum / (rt_losses as f64)
        } else {
            0.0
        };
        let payoff_ratio = if avg_loss_cash > 1e-12 {
            avg_win_cash / avg_loss_cash
        } else if avg_win_cash > 0.0 {
            99.0
        } else {
            1.0
        };
        let profit_factor = if loss_sum > 1e-12 {
            win_sum / loss_sum
        } else if win_sum > 0.0 {
            99.0
        } else {
            1.0
        };

        let total_net = spread_cash + inv_cash + rebate_fee_cash;
        let mean_spread_capture_bps = if gross_notional > 1e-9 {
            weighted_capture_bps / gross_notional
        } else {
            0.0
        };
        let mean_markout_bps = if gross_notional > 1e-9 {
            weighted_markout_bps / gross_notional
        } else {
            0.0
        };
        let net_margin_bps_of_notional = if gross_notional > 1e-9 {
            (total_net / gross_notional) * 10_000.0
        } else {
            0.0
        };
        let otr = (orders_submitted as f64) / (fills.len().max(1) as f64);
        let mean_abs_inv = if fills.is_empty() {
            0.0
        } else {
            sum_abs_inv / (fills.len() as f64)
        };

        Self {
            step_labels,
            cumulative_net_pnl: cum_net,
            cumulative_spread_capture: cum_spread,
            cumulative_inventory_pnl: cum_inv,
            cumulative_rebate_fee_pnl: cum_fee,
            underwater_drawdown_cash: uw_cash,
            total_spread_capture_cash: spread_cash,
            total_inventory_pnl_cash: inv_cash,
            total_rebate_fee_cash: rebate_fee_cash,
            total_net_pnl_cash: total_net,
            max_drawdown_cash: max_dd_cash,
            step_sharpe_ratio,
            mean_spread_capture_bps,
            mean_markout_bps,
            net_margin_bps_of_notional,
            gross_traded_lots: gross_lots,
            gross_traded_notional: gross_notional,
            order_to_trade_ratio: otr,
            peak_abs_inventory_lots: peak_abs_inv,
            mean_abs_inventory_lots: mean_abs_inv,
            round_trips,
            round_trip_win_rate,
            avg_win_cash,
            avg_loss_cash,
            payoff_ratio,
            profit_factor,
            max_consecutive_wins: max_w,
            max_consecutive_losses: max_l,
            blotter,
        }
    }
}

#[cfg(test)]
mod tests {
    use stratyx_core::{Result, Side, UnixNanos};

    use super::{
        BacktestTearsheetInput, BacktestTearsheetStats, L3FillRecord, L3TearsheetStats,
        unix_nanos_to_ymd,
    };

    #[test]
    fn civil_date_conversion_and_backtest_tearsheet_stats_reconcile() -> Result<()> {
        // 2024-02-29T16:00:00Z (leap day!) = 1_709_222_400 seconds
        let leap_ns = UnixNanos(1_709_222_400 * 1_000_000_000);
        assert_eq!(unix_nanos_to_ymd(leap_ns), Some((2024, 2, 29)));

        let n_periods = 300_usize;
        let symbols = vec![String::from("AAPL"), String::from("MSFT")];
        let base_ns = 1_672_704_000_000_000_000_u64; // 2023-01-03 UTC
        let day_ns = 86_400_000_000_000_u64;
        let mut ts = Vec::with_capacity(n_periods + 1);
        for t in 0..=n_periods {
            ts.push(UnixNanos(base_ns + (t as u64) * day_ns));
        }

        let mut weights = Vec::with_capacity(n_periods * 2);
        let mut asset_rets = Vec::with_capacity(n_periods * 2);
        let mut gross_rets = Vec::with_capacity(n_periods);
        let mut net_rets = Vec::with_capacity(n_periods);
        let mut bench_rets = Vec::with_capacity(n_periods);

        for t in 0..n_periods {
            let tf = t as f64;
            let w0 = if (t / 25) % 2 == 0 { 0.65 } else { 0.35 };
            let w1 = if (t / 25) % 2 == 0 { -0.25 } else { 0.45 };
            let r0 = 0.0009 + 0.011 * libm::sin(tf * 0.31);
            let r1 = 0.0006 + 0.009 * libm::cos(tf * 0.27);
            let rb = 0.0005 + 0.008 * libm::sin(tf * 0.29);
            weights.extend_from_slice(&[w0, w1]);
            asset_rets.extend_from_slice(&[r0, r1]);
            let gr = w0 * r0 + w1 * r1;
            gross_rets.push(gr);
            net_rets.push(gr - 0.00012);
            bench_rets.push(rb);
        }

        let stats = BacktestTearsheetStats::compute(&BacktestTearsheetInput {
            symbols: &symbols,
            close_timestamps: &ts,
            target_weights: &weights,
            asset_returns: &asset_rets,
            net_returns: &net_rets,
            gross_returns: &gross_rets,
            benchmark: Some(("SPY", &bench_rets)),
            initial_equity: 1_000_000.0,
            periods_per_year: 252.0,
            risk_free_per_period: 0.0,
            linear_cost_rate: 0.0003,
            sqrt_impact_y: 0.30,
            asset_volatilities: &[0.016, 0.015],
            asset_adv_notional: &[50_000_000.0, 50_000_000.0],
            carry_cost_per_period: &[0.00004, 0.00004],
        })?;

        assert!(!stats.monthly_returns.is_empty());
        assert!(!stats.yearly_returns.is_empty());
        assert!(!stats.top_drawdowns.is_empty());
        assert!(stats.relative_stats.is_some());
        assert_eq!(stats.distribution.bin_centers_pct.len(), 24);

        // Exact Gross -> Friction -> Net accounting bridge check
        let bridge = stats.friction.gross_pnl_cash
            - stats.friction.linear_spread_fee_cash
            - stats.friction.sqrt_impact_cash
            - stats.friction.borrow_carry_cash;
        assert!((bridge - stats.friction.net_pnl_cash).abs() < 1e-6);
        Ok(())
    }

    #[test]
    fn l3_pnl_decomposition_matches_exact_mark_to_mid_identity() {
        let fills = vec![
            L3FillRecord {
                timestamp_ns: UnixNanos(1_000_000),
                client_order_id: 1,
                side: Side::Buy,
                is_maker: true,
                fill_price: 100.00,
                mid_at_fill: 100.02,
                mid_after_horizon: 100.04,
                qty_lots: 10,
                fee_cash: -0.15, // maker rebate
            },
            L3FillRecord {
                timestamp_ns: UnixNanos(2_000_000),
                client_order_id: 2,
                side: Side::Sell,
                is_maker: true,
                fill_price: 100.06,
                mid_at_fill: 100.05,
                mid_after_horizon: 100.04,
                qty_lots: 10,
                fee_cash: -0.15,
            },
        ];
        let st = L3TearsheetStats::compute(
            UnixNanos(0),
            UnixNanos(3_000_000),
            100.01,
            100.05,
            4,
            &fills,
        );
        // Gross cash = -1000.00 + 1000.60 = +0.60; rebates = +0.30 -> net = +0.90
        assert!((st.total_spread_capture_cash - 0.30).abs() < 1e-9);
        assert!((st.total_inventory_pnl_cash - 0.30).abs() < 1e-9);
        assert!((st.total_rebate_fee_cash - 0.30).abs() < 1e-9);
        assert!((st.total_net_pnl_cash - 0.90).abs() < 1e-9);
        assert_eq!(st.round_trips, 1);
        assert!((st.round_trip_win_rate - 1.0).abs() < 1e-9);
    }
}
