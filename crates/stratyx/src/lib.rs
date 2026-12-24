//! **Stratyx** — Institutional Algorithmic Trading, Market Microstructure, Optimal Execution,
//! Market Making, Transaction Cost Analysis (`TCA`), and Quantitative Strategy Engine.
//!
//! ## Two-Tier Public Surface
//!
//! 1. **Tier-1 Practitioner Front Door (Crate Root & [`prelude`]):** Re-exports [`stratyx_api`]
//!    workflows ([`Feed`], [`Universe`], [`StrategySpec`], [`OrderMandate`], [`ExecMethod`],
//!    [`RiskPolicy`], [`Tca`], [`Report`], [`Show`], [`set_show_handler`], and compiled-in zero-I/O
//!    [`datasets`]).
//! 2. **Tier-2 Engine Building Blocks:** Submodules [`core`], [`book`], [`wire`], [`data`],
//!    [`signals`], [`oms`], [`execution`], [`strategy`], [`sim`], [`analytics`], [`reports`],
//!    [`api`], and (when `feature = "live"` is enabled) [`live`].
//!
//! With `default-features = false`, the entire facade compiles cleanly to `wasm32-unknown-unknown`
//! with zero OS, file, network, or async-runtime dependencies.

pub use stratyx_analytics as analytics;
pub use stratyx_api as api;
pub use stratyx_book as book;
pub use stratyx_core as core;
pub use stratyx_data as data;
pub use stratyx_execution as execution;
pub use stratyx_oms as oms;
pub use stratyx_reports as reports;
pub use stratyx_signals as signals;
pub use stratyx_sim as sim;
pub use stratyx_strategy as strategy;
pub use stratyx_wire as wire;

#[cfg(feature = "live")]
pub use stratyx_live as live;

// Tier-1 Practitioner Front Door re-exported at the root (`use stratyx::*;` or `use stratyx::prelude::*;`)
pub use stratyx_api::{
    AvellanedaStoikovBuilder, BacktestBuilder, BacktestMetrics, BacktestRun, BarStepContext,
    BasketExecutionRun, BenchmarkSpec, ConcentratedAmmSimulation, CustomReplayBuilder, ExecMethod,
    ExecutionComparison, Feed, GlftBuilder, KalmanPairsBuilder, MethodTrajectoryResult,
    OrderMandate, OrderMandateBuilder, ReplayBuilder, ReplayMetrics, ReplayRun, Report,
    ReportTheme, RiskPolicy, RiskPolicyBuilder, Show, ShowHandler, StrategyComparison,
    StrategySpec, Tca, TcaRun, TrendCarryBuilder, Universe, UniverseBuilder, WalkForwardRun,
    datasets, dispatch_show_html, script, set_show_handler, simulate_concentrated_amm,
};
pub use stratyx_core::{Error, Result, ValidationIssue, ValidationReport};
pub use stratyx_reports::TearsheetSummary;

/// Ergonomic prelude re-exporting both Tier-1 practitioner workflows and primary Tier-2 primitives.
pub mod prelude {
    pub use crate::analytics::{
        CscvPboResult, ImplementationShortfallBreakdown, VenueScorecard,
        cscv_probability_of_backtest_overfitting, deflated_sharpe_ratio, pearson_ic,
        probabilistic_sharpe_ratio, spearman_rank_ic,
    };
    pub use crate::api::{
        BacktestRun, BarStepContext, BenchmarkSpec, ConcentratedAmmSimulation, CustomReplayBuilder,
        ExecMethod, ExecutionComparison, Feed, OrderMandate, ReplayRun, Report, ReportTheme,
        RiskPolicy, Show, StrategyComparison, StrategySpec, Tca, TcaRun, Universe, datasets,
        set_show_handler, simulate_concentrated_amm,
    };
    pub use crate::book::{
        AmmSwapOutcome, AuctionOrder, BookEvent, BookLevel, CallAuctionResult, ConcentratedAmmPool,
        ConcentratedRange, ConsolidatedBook, ConstantProductPool, IncomingOrder, L2Book,
        L2PriceBook, L3BookCapacity, L3SlabBook, LvrTracker, MatchFill, MatchOutcome,
        MatchingAlgorithm, MatchingEngine, PegMode, TimeInForce, TopOfBook, solve_call_auction,
    };
    pub use crate::core::{
        AccountId, AssetClass, Bps, ClientOrderId, Clock, Error, FeeSchedule, InstrumentSpec,
        LiquidityRole, LotQty, PriceTicks, Result, Side, SimClock, StrategyId, SymbolId,
        TickLadder, TickScale, UnixNanos, ValidationReport, VenueId, VenueOrderId,
    };
    pub use crate::data::{Bar, BarAggregator, BarSpec, FundamentalPoint, OptionChainSnapshot};
    pub use crate::execution::{
        ExecutionBenchmark, ParentOrder, SmartOrderRouter, VenueQuoteSnapshot,
        almgren_chriss_inventory_schedule, obizhaeva_wang_schedule,
    };
    pub use crate::oms::{
        AccountLedger, KillSwitch, OmsManager, Order, OrderState, OrderType, PositionTracker,
        PreTradeRiskGate, PreTradeRiskLimits, RiskRejectMask,
    };
    pub use crate::reports::{TearsheetSummary, render_blotter_text, render_tearsheet_html};
    pub use crate::signals::{
        FeatureVector, GbdtEnsemble, HawkesIntensity, HayashiYoshidaCovariance, IrregularEwma,
        KalmanPairFilter, LinearScorer, ModelInference, MultiLevelOfi, NeuralSequenceModel,
        OnlineKyleLambda, OrderFlowImbalance, PcaFactorModel,
    };
    pub use crate::sim::{
        EventSimulator, L3BookReplayBundle, L3DepthHeatmapSnapshot, L3ReplaySimulator,
        LatencyProfile, MftSimulatedFill, MftSimulationConfig, MftSimulationResult,
        MultiAssetEventSimulator, QueueDepletionModel, QueueDepletionTracePoint,
        QueueOrderTraceState, RestingQueuePosition,
    };
    pub use crate::strategy::{
        AnalyticalMultiAssetValuator, AsQuoteEngine, AsQuoteParams, GlftQuoteEngine,
        GlftQuoteParams, InstrumentValuation, MultiAssetValuationSource, OrderCommand,
        PortfolioTargetSource, SpeedRegime, Strategy as EngineStrategy, StrategyArchetype,
        StrategyContext, StrategyTemplateDescriptor, VolSurfaceSource,
        canonical_strategy_templates,
    };
    pub use crate::wire::{
        FixNewOrderSingle, FixSessionHeader, FixTagCursor, HdrLatencyHistogram, ItchMessage,
        JournalFrameHeader, JournalReader, MoldUdp64Cursor, SbeBookLevelEntry, SbeGroupCursor,
        SbeMessageHeader, append_journal_frame, encode_fix_new_order_single,
        parse_fix_decimal_scaled,
    };
}

/// Optional native filesystem helpers enabled by `feature = "io"`.
#[cfg(feature = "io")]
pub mod io {
    use std::path::Path;

    use crate::{Error, Feed, Result, Show, Tca, Universe};

    /// Writes any [`Show`] workflow output's self-contained HTML5 tearsheet to `path`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if filesystem write fails.
    pub fn write_html<S: Show>(item: &S, path: impl AsRef<Path>) -> Result<()> {
        std::fs::write(path.as_ref(), item.to_html())
            .map_err(|e| Error::invalid("io.write_html", e.to_string()))
    }

    /// Loads an L3 CSV [`Feed`] from disk.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if reading or CSV validation fails.
    pub fn read_l3_feed(path: impl AsRef<Path>, price_scale: f64) -> Result<Feed> {
        let text = std::fs::read_to_string(path.as_ref())
            .map_err(|e| Error::invalid("io.read_l3_feed", e.to_string()))?;
        Feed::from_l3_csv(&text, price_scale)
    }

    /// Loads a multi-asset bar [`Universe`] from disk.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if reading or CSV validation fails.
    pub fn read_universe_bars(path: impl AsRef<Path>, price_scale: f64) -> Result<Universe> {
        let text = std::fs::read_to_string(path.as_ref())
            .map_err(|e| Error::invalid("io.read_universe_bars", e.to_string()))?;
        Universe::from_bars_csv(&text, price_scale)
    }

    /// Loads a post-trade fill blotter [`Tca`] builder from disk.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if reading or CSV validation fails.
    pub fn read_fills_tca(path: impl AsRef<Path>) -> Result<Tca> {
        let text = std::fs::read_to_string(path.as_ref())
            .map_err(|e| Error::invalid("io.read_fills_tca", e.to_string()))?;
        Tca::from_fills_csv(&text)
    }
}

/// Returns the semantic version of the compiled `stratyx` engine.
#[must_use]
pub const fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Evaluates Perold 4-part Implementation Shortfall TCA from a JSON request string.
///
/// # Errors
///
/// Returns [`Error::Validation`] if JSON deserialization or domain validation fails.
pub fn evaluate_tca_json(request_json: &str) -> Result<String> {
    let req: analytics::ImplementationShortfallInput = serde_json::from_str(request_json)
        .map_err(|e| Error::invalid("request_json", e.to_string()))?;
    let breakdown = analytics::ImplementationShortfallBreakdown::compute(&req)?;
    serde_json::to_string(&breakdown).map_err(|e| Error::invalid("response_json", e.to_string()))
}

/// Renders both the 80-column ASCII blotter and self-contained HTML5 tearsheet from a JSON
/// [`TearsheetSummary`].
///
/// # Errors
///
/// Returns [`Error::Validation`] if `summary_json` is malformed.
pub fn render_tearsheet_from_json(
    summary_json: &str,
    theme: ReportTheme,
) -> Result<(String, String)> {
    let summary: TearsheetSummary = serde_json::from_str(summary_json)
        .map_err(|e| Error::invalid("summary_json", e.to_string()))?;
    let text = reports::render_blotter_text(&summary);
    let html = reports::render_tearsheet_html(&summary, theme);
    Ok((text, html))
}

#[cfg(test)]
mod tests {
    use crate::prelude::*;
    use crate::{evaluate_tca_json, render_tearsheet_from_json, version};

    #[test]
    fn facade_tier1_prelude_and_json_entrypoints_roundtrip_cleanly() -> Result<()> {
        assert_eq!(version(), "0.1.0");
        let feed = datasets::l3_equity_feed()?;
        let strat = StrategySpec::avellaneda_stoikov().quote_lots(15).build()?;
        let run = feed.replay(strat).build()?;
        assert!(run.to_html().contains("STRATYX L3 MICROSTRUCTURE REPLAY"));

        let tca_out = evaluate_tca_json(
            r#"{
                "side": "Buy",
                "target_qty": 1000.0,
                "executed_qty": 1000.0,
                "decision_price": 50.0,
                "arrival_price": 50.05,
                "avg_fill_price": 50.12,
                "horizon_close_price": 50.20,
                "explicit_fees_cash": 5.0
            }"#,
        )?;
        assert!(tca_out.contains("total_shortfall_bps"));

        let (txt, html) = render_tearsheet_from_json(
            r#"{
                "title": "Almgren-Chriss SOR Mandate",
                "sharpe_ratio": 2.1,
                "deflated_sharpe_prob": 0.96,
                "max_drawdown_pct": 4.2,
                "fill_count": 320,
                "tca": null,
                "equity_curve": [100.0, 101.0, 102.4]
            }"#,
            ReportTheme::Auto,
        )?;
        assert!(txt.contains("Almgren-Chriss SOR Mandate"));
        assert!(html.contains("<!DOCTYPE html>"));
        Ok(())
    }
}
