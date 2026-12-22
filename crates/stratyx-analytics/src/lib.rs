//! Institutional Transaction Cost Analysis (`TCA`) and Quantitative Alpha / Overfitting Analytics
//! (`P7`: `AN01`–`AN02`):
//! - **TCA & Microstructure Markouts (`AN01`):** Pre-trade square-root market-impact & optimal-horizon
//!   estimator, Perold (1988) 4-component Implementation Shortfall decomposition, $O(1)$ streaming
//!   multi-horizon [`StreamingMarkoutWheel`], [`VenueScorecard`] aggregation, and A/B routing
//!   minimum-sample-size statistical power calculator;
//! - **Alpha Rigor, Overfitting Guards & Sizing (`AN02`):** Pearson `IC` & Spearman `RankIC`,
//!   multi-horizon alpha decay half-life, Purged & Embargoed K-Fold CV splitters, Bailey & López de
//!   Prado `PSR`, `DSR`, and Combinatorially Symmetric Cross-Validation (`CSCV / PBO`), square-root
//!   strategy capacity, fractional Kelly, volatility targeting, and CPPI drawdown brakes.
//!
//! Pure Rust and `wasm32-unknown-unknown` compatible.

pub mod alpha;
pub mod risk;
pub mod tca;
pub mod tearsheet_stats;

pub use alpha::{
    CscvPboResult, PurgedFoldSplit, alpha_decay_half_life, cppi_drawdown_brake_multiplier,
    cscv_logit_samples, cscv_probability_of_backtest_overfitting, deflated_sharpe_ratio,
    estimate_sqrt_capacity_notional, fractional_kelly_leverage, pearson_ic,
    probabilistic_sharpe_ratio, purged_embargoed_kfold_splits, spearman_rank_ic,
    volatility_target_scale,
};
pub use risk::{PortfolioRiskMetrics, rolling_sharpe_series, underwater_drawdown_from_equity};
pub use tca::{
    ImplementationShortfallBreakdown, ImplementationShortfallInput, MarkoutPoint, MarkoutProfile,
    PreTradeImpactEstimate, StreamingMarkoutWheel, VenueScorecard, ab_routing_min_sample_size,
    compute_venue_scorecards, estimate_pre_trade_impact,
};
pub use tearsheet_stats::{
    AssetAttributionRow, BacktestTearsheetInput, BacktestTearsheetStats, BenchmarkRelativeStats,
    DrawdownEpisode, L3BlotterRow, L3FillRecord, L3TearsheetStats, MonthlyReturnRow,
    PerformanceColumnStats, ReturnDistributionStats, TradingFrictionStats, YearlyReturnBar,
    format_date_or_step, format_intraday_time, unix_nanos_to_ymd,
};
