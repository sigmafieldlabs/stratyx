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

/// Pathwise simulation summary for a `Uniswap v3` concentrated-liquidity LP position with
/// Loss-Versus-Rebalancing (`LVR`) and CEX perpetual delta-hedging.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ConcentratedAmmSimulation {
    /// Starting pool marginal spot price.
    pub initial_spot: f64,
    /// Ending pool marginal spot price after all swaps.
    pub final_spot: f64,
    /// Cumulative LP fee revenue earned by the position in quote (`token1`) currency.
    pub lp_fees_earned_quote: f64,
    /// Cumulative realized pathwise Loss-Versus-Rebalancing (`LVR`) in quote currency.
    pub cumulative_lvr_quote: f64,
    /// Net LP fee revenue minus realized `LVR` (`lp_fees_earned_quote - cumulative_lvr_quote`).
    pub net_fee_minus_lvr_quote: f64,
    /// Final LP base-token (`token0`) option-equivalent delta exposure.
    pub final_lp_delta: f64,
    /// Cumulative signed CEX perpetual hedge trades executed (`token0` units).
    pub cumulative_cex_hedge_delta: f64,
    /// Number of CEX delta-rebalance trades triggered outside `hedge_band_token0`.
    pub hedge_trade_count: u32,
    /// Total discrete tick boundaries crossed across the swap path.
    pub ticks_crossed: u32,
    /// Whether spot approached the LP range boundary and flagged a range recenter.
    pub recenter_triggered: bool,
}

/// Simulates a `Uniswap v3` concentrated-liquidity LP range `[price_lower, price_upper]` with
/// CEX perpetual delta-hedging and pathwise `LVR` tracking across a sequence of signed swaps
/// (`> 0` sells `token0` for `token1`; `< 0` sells `token1` for `token0`).
///
/// # Errors
///
/// Returns [`stratyx_core::Error::Validation`] if prices, fee tier, liquidity, or swaps are invalid.
pub fn simulate_concentrated_amm(
    initial_spot: f64,
    fee_whole_bps: i32,
    price_lower: f64,
    price_upper: f64,
    liquidity: f64,
    hedge_band_token0: f64,
    signed_swaps: &[f64],
) -> stratyx_core::Result<ConcentratedAmmSimulation> {
    use stratyx_book::{ConcentratedAmmPool, ConcentratedRange, price_to_tick};
    use stratyx_core::{Bps, Error};
    use stratyx_strategy::UniswapV3LpHedgeController;

    if signed_swaps.is_empty() {
        return Err(Error::invalid(
            "amm_sim.swaps",
            "signed_swaps must contain at least one swap",
        ));
    }
    let spacing = 10_i32;
    let fee = Bps::from_whole_bps(fee_whole_bps);
    let mut pool = ConcentratedAmmPool::new(initial_spot, fee, spacing)?;

    let raw_lo = price_to_tick(price_lower);
    let raw_hi = price_to_tick(price_upper);
    let lo_tick = raw_lo.div_euclid(spacing) * spacing;
    let hi_tick = (raw_hi.div_euclid(spacing) + 1) * spacing;
    pool.mint_range(lo_tick, hi_tick, liquidity)?;

    // Ambient background liquidity so large swaps crossing outside `[lo_tick, hi_tick]` traverse
    // the LP boundary cleanly rather than reverting the pool.
    let bg_lo = (lo_tick - 4_000).div_euclid(spacing) * spacing;
    let bg_hi = (hi_tick + 4_000).div_euclid(spacing) * spacing;
    let bg_liq = (liquidity * 0.25).max(1.0);
    pool.mint_range(bg_lo, bg_hi, bg_liq)?;

    let range = ConcentratedRange::new(price_lower, price_upper, liquidity)?;
    let mut ctrl = UniswapV3LpHedgeController::new(range, initial_spot, hedge_band_token0, 0.10);

    let mut fees_quote = 0.0_f64;
    let mut cum_lvr = 0.0_f64;
    let mut cum_hedge = 0.0_f64;
    let mut hedge_count = 0_u32;
    let mut ticks_crossed = 0_u32;
    let mut recenter = false;

    for (idx, &sw) in signed_swaps.iter().enumerate() {
        if !sw.is_finite() || sw.abs() <= 1e-12 {
            return Err(Error::invalid(
                format!("amm_sim.swaps[{idx}]"),
                "each swap amount must be finite and non-zero",
            ));
        }
        let pre_spot = pool.spot_price();
        let in_range = pre_spot >= price_lower && pre_spot <= price_upper;
        let lp_share = if in_range {
            liquidity / pool.active_liquidity().max(liquidity)
        } else {
            0.0
        };
        let out = if sw > 0.0 {
            let res = pool.swap_exact_in(true, sw)?;
            fees_quote += res.fee_paid_in * res.post_spot_price * lp_share;
            res
        } else {
            let res = pool.swap_exact_in(false, -sw)?;
            fees_quote += res.fee_paid_in * lp_share;
            res
        };
        ticks_crossed = ticks_crossed.saturating_add(out.ticks_crossed);
        let (hedge_delta, should_recenter, lvr) = ctrl.on_spot_tick(out.post_spot_price);
        cum_lvr = lvr;
        if hedge_delta.abs() > 1e-12 {
            cum_hedge += hedge_delta;
            hedge_count = hedge_count.saturating_add(1);
        }
        if should_recenter {
            recenter = true;
        }
    }

    let final_spot = pool.spot_price();
    Ok(ConcentratedAmmSimulation {
        initial_spot,
        final_spot,
        lp_fees_earned_quote: fees_quote,
        cumulative_lvr_quote: cum_lvr,
        net_fee_minus_lvr_quote: fees_quote - cum_lvr,
        final_lp_delta: range.lp_delta(final_spot),
        cumulative_cex_hedge_delta: cum_hedge,
        hedge_trade_count: hedge_count,
        ticks_crossed,
        recenter_triggered: recenter,
    })
}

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
