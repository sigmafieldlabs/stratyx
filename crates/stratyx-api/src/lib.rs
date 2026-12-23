//! **Stratyx Tier-1 Practitioner Front Door (`stratyx-api`)**.
//!
//! Organizes the full breadth of Stratyx's 15-crate engine behind a concise, discoverable workflow
//! surface shared across Rust, Python (`PyO3`), and browser WebAssembly (`wasm-bindgen`):
//! - [`Feed`] — L3/L2/DBN/Bar feeds, 9-clock bar resampling, and queue-aware [`Feed::replay`];
//! - [`Universe`] — Multi-asset OHLCV + look-ahead-safe Point-in-Time (`PIT`) fundamentals,
//!   square-root impact [`Universe::backtest`], and `DSR` + `CSCV / PBO` [`Universe::compare`];
//! - [`StrategySpec`] — `"type"`-tagged JSON & fluent builders across Avellaneda–Stoikov, GLFT,
//!   Options MM, Uniswap v3 LP + Hedger, Kalman Pairs, TSMOM + Carry, PIT Factors, and ML;
//! - [`OrderMandate`] & [`ExecMethod`] — Side-by-side `TWAP`, `U-Shape VWAP`, `POV`,
//!   `Almgren–Chriss`, and `Obizhaeva–Wang` execution frontier comparisons;
//! - [`RiskPolicy`] — SEC Rule 15c3-5 / MiFID II RTS 6 & RTS 9 pre-trade firewall builder;
//! - [`Tca`] — Perold 4-component Implementation Shortfall waterfalls & MiFID II venue scorecards;
//! - [`Show`] & [`set_show_handler`] — Uniform 80-column `Display` blotters + zero-CDN light/dark
//!   inline-SVG HTML5 tearsheets;
//! - [`datasets`] — Compiled-in zero-I/O datasets working identically in native and WASM builds.

pub mod datasets;
pub mod execution;
pub mod feed;
pub mod risk;
pub mod script;
pub mod show;
pub mod strategy;
pub mod tca;
pub mod universe;

pub use execution::{
    BasketExecutionRun, ExecMethod, ExecutionComparison, MethodTrajectoryResult, OrderMandate,
    OrderMandateBuilder,
};
pub use feed::{CustomReplayBuilder, Feed, ReplayBuilder, ReplayMetrics, ReplayRun};
pub use risk::{RiskPolicy, RiskPolicyBuilder};
pub use show::{Show, ShowHandler, dispatch_show_html, set_show_handler};
pub use strategy::{
    AvellanedaStoikovBuilder, GlftBuilder, KalmanPairsBuilder, StrategySpec, TrendCarryBuilder,
};
pub use stratyx_reports::{Report, ReportTheme};
pub use tca::{Tca, TcaRun};
pub use universe::{
    BacktestBuilder, BacktestMetrics, BacktestRun, BarStepContext, BenchmarkSpec,
    StrategyComparison, Universe, UniverseBuilder, WalkForwardRun,
};

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use stratyx_core::Result;
    use stratyx_data::BarSpec;
    use stratyx_reports::MAX_TEXT_WIDTH;

    use crate::{ExecMethod, RiskPolicy, Show, StrategySpec, datasets, set_show_handler};

    #[test]
    fn tier1_datasets_l3_replay_execution_frontier_tournament_and_tca_work_end_to_end() -> Result<()>
    {
        // 1. Custom show handler verification
        let captured = Rc::new(RefCell::new(String::new()));
        let cap_clone = Rc::clone(&captured);
        set_show_handler(Some(Box::new(move |html| {
            *cap_clone.borrow_mut() = html.to_owned();
            Ok(())
        })));

        // 2. L3 Feed replay + 9-clock bar resampling
        let feed = datasets::l3_equity_feed()?;
        let bars = feed.resample(BarSpec::Volume {
            lots_per_bar: stratyx_core::LotQty(250),
        });
        assert!(!bars.is_empty());

        let mm = StrategySpec::avellaneda_stoikov()
            .risk_aversion(0.05)
            .quote_lots(20)
            .build()?;
        let risk = RiskPolicy::builder()
            .max_order_lots(500)
            .max_position_lots(2_000)
            .build()?;
        let replay = feed.replay(mm).risk_policy(risk).build()?;
        assert!(replay.results.events_processed >= 10);
        assert!(
            replay
                .to_text()
                .lines()
                .all(|l| l.chars().count() <= MAX_TEXT_WIDTH)
        );
        replay.show()?;
        assert!(captured.borrow().contains("<!DOCTYPE html>"));
        set_show_handler(None);

        // 3. Multi-algorithm Optimal Execution Frontier
        let mandate = datasets::execution_mandate()?;
        let exec_cmp = feed.compare_execution(
            &mandate,
            &[
                ExecMethod::Twap,
                ExecMethod::Vwap {
                    u_shape_curvature: 1.2,
                },
                ExecMethod::AlmgrenChriss {
                    risk_aversion_lambda: 1e-4,
                    alpha_drift: 0.0,
                },
                ExecMethod::ObizhaevaWang {
                    resilience_rho: 0.15,
                },
            ],
        )?;
        assert_eq!(exec_cmp.trajectories.len(), 4);
        assert!(exec_cmp.to_html().contains("<svg"));

        // 4. Multi-Asset Universe Tournament (`DSR` + `CSCV / PBO`)
        let univ = datasets::multi_asset_universe()?;
        let s_pairs = StrategySpec::kalman_pairs().build()?;
        let s_trend = StrategySpec::trend_carry().lookback_bars(5).build()?;
        let s_factor = StrategySpec::pit_factor("eps", 0.25, 1.0)?;
        let tournament = univ.compare(&[
            ("Kalman Pairs", s_pairs),
            ("TSMOM + Carry", s_trend),
            ("PIT EPS L/S", s_factor),
        ])?;
        assert_eq!(tournament.candidates.len(), 3);
        assert!(tournament.cscv_pbo.is_some());
        assert!(tournament.to_text().contains("Kalman Pairs"));

        // 5. Post-trade TCA Perold Waterfall + Venue Scorecards
        let tca_run = datasets::sample_fills_tca()?;
        assert_eq!(tca_run.venue_scorecards.len(), 4);
        assert!(tca_run.to_html().contains("IEX_DARK"));

        // 6. StrategySpec JSON roundtrip + Walk-Forward + Basket Matrix Almgren-Chriss
        let json_spec = StrategySpec::from_json(
            r#"{"type":"glft_market_maker","gamma":0.05,"sigma_ticks":2.0,"intensity_a":1.5,"kappa":1.2,"quote_lots":25,"max_inventory_lots":200}"#,
        )?;
        assert!(json_spec.to_json()?.contains("glft_market_maker"));

        let s_pipe = StrategySpec::modular_pipeline(
            3,
            stratyx_strategy::ModularStrategyPipeline::default(),
        )?;
        let bt_pipe = univ.backtest(s_pipe.clone()).build()?;
        assert!(bt_pipe.results.risk_metrics.is_some());
        assert!(bt_pipe.to_html().contains("Underwater Drawdown"));

        let wf = univ.walk_forward(
            stratyx_sim::ValidationSplitMode::Holdout {
                train_periods: univ.n_periods() / 2,
            },
            &[
                ("Kalman Pairs", StrategySpec::kalman_pairs().build()?),
                ("5-Stage Pipeline", s_pipe),
            ],
        )?;
        assert_eq!(wf.validation.folds.len(), 1);
        assert!(wf.to_text().contains("WALK-FORWARD"));

        let basket = crate::OrderMandate::solve_basket(
            &["NVDA", "SPY"],
            &stratyx_execution::MultiAssetAcSpec {
                initial_quantities: vec![5_000.0, 0.0],
                horizon_sec: 900.0,
                steps: 6,
                risk_aversion: 1e-4,
                temp_impact_matrix: vec![0.04, 0.0, 0.0, 0.0005],
                covariance_matrix: vec![0.04, 0.035, 0.035, 0.038],
                perm_impact_matrix: None,
            },
        )?;
        assert!(basket.to_html().contains("MATRIX ALMGREN-CHRISS"));
        Ok(())
    }
}
