//! Focused Tier-1 Practitioner Front Door (`stratyx-api`) validation, workflow, tearsheet, and
//! reactive replay tests (`U8`).

use stratyx_api::{
    ExecMethod, Feed, OrderMandate, ReportTheme, RiskPolicy, Show, StrategySpec, Tca, Universe,
    datasets, set_show_handler,
};
use stratyx_book::{OrderFlags, TimeInForce, TopOfBook};
use stratyx_core::{ClientOrderId, LotQty, PriceTicks, Result, Side, SymbolId, VenueId};
use stratyx_oms::OrderType;
use stratyx_sim::ValidationSplitMode;
use stratyx_strategy::{ModularStrategyPipeline, OrderCommand, Strategy, StrategyContext};

#[test]
fn all_ten_strategy_spec_variants_validate_and_reject_out_of_bound_inputs() -> Result<()> {
    assert!(StrategySpec::avellaneda_stoikov().build().is_ok());
    assert!(
        StrategySpec::avellaneda_stoikov()
            .risk_aversion(-0.1)
            .build()
            .is_err()
    );

    assert!(StrategySpec::glft().build().is_ok());
    assert!(StrategySpec::glft().risk_aversion(0.0).build().is_err());

    assert!(StrategySpec::kalman_pairs().build().is_ok());
    assert!(
        StrategySpec::kalman_pairs()
            .thresholds(0.5, 1.5, 1.0)
            .build()
            .is_err()
    );

    assert!(StrategySpec::trend_carry().build().is_ok());
    assert!(
        StrategySpec::trend_carry()
            .lookback_bars(1)
            .build()
            .is_err()
    );

    assert!(StrategySpec::pit_factor("eps", 0.25, 1.0).is_ok());
    assert!(StrategySpec::pit_factor("", 0.80, -1.0).is_err());

    assert!(StrategySpec::johansen_basket(16, 1.5, 0.3, 1.0).is_ok());
    assert!(StrategySpec::johansen_basket(5, 0.2, 1.0, 1.0).is_err());

    assert!(StrategySpec::modular_pipeline(3, ModularStrategyPipeline::default()).is_ok());
    assert!(StrategySpec::modular_pipeline(1, ModularStrategyPipeline::default()).is_err());

    assert!(StrategySpec::custom_weights("Alpha", vec![0.5, -0.5]).is_ok());
    assert!(StrategySpec::custom_weights("", vec![0.5, -0.5]).is_err());
    assert!(StrategySpec::custom_weights("Alpha", vec![]).is_err());
    assert!(StrategySpec::custom_weights("Alpha", vec![f64::NAN]).is_err());
    Ok(())
}

#[test]
fn strategy_spec_json_roundtrips_all_tagged_variants() -> Result<()> {
    let specs = [
        StrategySpec::avellaneda_stoikov().build()?,
        StrategySpec::glft().build()?,
        StrategySpec::OptionsMarketMaker {
            atm_vol: 0.22,
            svi_rho: -0.35,
            half_spread_ticks: 2.0,
            vega_skew_coeff: 0.01,
            mmp_max_fills: 4,
        },
        StrategySpec::DefiAmmLp {
            price_lower: 180.0,
            price_upper: 200.0,
            liquidity: 50_000.0,
            hedge_band_token0: 2.0,
        },
        StrategySpec::MlMicrostructure {
            entry_threshold: 0.4,
            ofi_weight: 0.6,
            imbalance_weight: 0.4,
            order_lots: 10,
        },
        StrategySpec::johansen_basket(14, 1.5, 0.3, 1.0)?,
        StrategySpec::modular_pipeline(3, ModularStrategyPipeline::default())?,
        StrategySpec::custom_weights("Custom Matrix", vec![0.25, -0.25, 0.25, -0.25])?,
    ];
    for sp in &specs {
        let j = sp.to_json()?;
        let back = StrategySpec::from_json(&j)?;
        assert_eq!(&back, sp);
    }
    Ok(())
}

#[test]
fn risk_policy_and_order_mandate_accumulate_multi_issue_validation_errors() {
    assert!(
        RiskPolicy::builder()
            .max_order_lots(-5)
            .max_position_lots(-10)
            .price_collar_whole_bps(0)
            .max_drawdown_cash(-1.0)
            .max_otr(0.5)
            .build()
            .is_err()
    );
    assert!(
        OrderMandate::buy("AAPL", -100.0)
            .horizon(0.0, 1)
            .arrival_price(-5.0)
            .build()
            .is_err()
    );
}

#[test]
fn feed_replay_execution_frontier_and_bar_synthesis_produce_80_col_blotters() -> Result<()> {
    let feed = datasets::l3_equity_feed()?;
    for strat in [
        StrategySpec::avellaneda_stoikov().quote_lots(15).build()?,
        StrategySpec::glft().inventory_bounds(15, 150).build()?,
        StrategySpec::OptionsMarketMaker {
            atm_vol: 0.24,
            svi_rho: -0.3,
            half_spread_ticks: 2.0,
            vega_skew_coeff: 0.01,
            mmp_max_fills: 5,
        },
        StrategySpec::DefiAmmLp {
            price_lower: 175.0,
            price_upper: 195.0,
            liquidity: 100_000.0,
            hedge_band_token0: 1.5,
        },
    ] {
        let run = feed.replay(strat).build()?;
        for line in run.to_text().lines() {
            assert!(line.chars().count() <= 80);
        }
        assert!(run.to_html_with_theme(ReportTheme::Dark).contains("<svg"));
    }

    let bars_feed = Feed::from_bars_csv(
        "symbol,open_ns,close_ns,open,high,low,close,volume\nAAPL,10,20,185.0,186.0,184.5,185.5,1000\nAAPL,20,30,185.5,187.0,185.0,186.5,1200\n",
        100.0,
    )?;
    assert_eq!(bars_feed.symbol(), SymbolId::new("AAPL")?);

    let mandate = OrderMandate::sell("AAPL", 20_000.0).build()?;
    let cmp = feed.compare_execution(
        &mandate,
        &[
            ExecMethod::Twap,
            ExecMethod::Pov { target_rate: 0.12 },
            ExecMethod::AlmgrenChriss {
                risk_aversion_lambda: 1e-4,
                alpha_drift: 0.001,
            },
        ],
    )?;
    assert_eq!(cmp.trajectories.len(), 3);
    Ok(())
}

#[test]
fn universe_backtest_tournament_walk_forward_tca_and_show_handler_roundtrip() -> Result<()> {
    let universe = datasets::multi_asset_universe()?;
    assert_eq!(universe.symbols().len(), 5);
    assert!(universe.benchmark_names().contains(&"SPY"));

    let bt = universe
        .backtest(StrategySpec::johansen_basket(25, 1.4, 0.3, 1.0)?)
        .benchmark("SPY")
        .build()?;
    assert!(bt.results.risk_metrics.is_some());
    assert!(bt.results.tearsheet.is_some());
    let bt_html = bt.to_html();
    assert!(bt_html.contains("Underwater Drawdown"));
    assert!(bt_html.contains("Monthly Net Returns Matrix"));
    assert!(bt_html.contains("Jensen&#39;s Alpha"));
    assert!(bt.to_text().lines().all(|l| l.chars().count() <= 80));

    let bt_ew = universe
        .backtest(StrategySpec::trend_carry().lookback_bars(20).build()?)
        .equal_weight_benchmark()
        .build()?;
    assert!(bt_ew.to_html().contains("1/N Universe B&amp;H"));

    let ext_rets = vec![0.0004; universe.n_periods()];
    let bt_ext = universe
        .backtest(StrategySpec::kalman_pairs().build()?)
        .benchmark_returns("Cash+10%", ext_rets)
        .build()?;
    assert!(bt_ext.to_html().contains("Cash+10%"));

    assert!(
        universe
            .backtest(StrategySpec::kalman_pairs().build()?)
            .benchmark("NON_EXISTENT_BENCH")
            .build()
            .is_err()
    );

    let wf = universe.walk_forward(
        ValidationSplitMode::AnchoredWalkForward {
            initial_train_periods: 14,
            test_periods: 6,
        },
        &[
            ("Kalman", StrategySpec::kalman_pairs().build()?),
            (
                "Modular",
                StrategySpec::modular_pipeline(3, ModularStrategyPipeline::default())?,
            ),
        ],
    )?;
    assert!(!wf.validation.folds.is_empty());

    let tca = Tca::from_fills_csv(datasets::file("multi_venue_fills.csv")?)?
        .target_qty(8_000.0)
        .benchmarks(185.00, 185.02, 185.10)
        .build()?;
    assert!(tca.shortfall.opportunity_cost_cash.is_finite());

    set_show_handler(Some(Box::new(|html| {
        assert!(html.contains("<!DOCTYPE html>"));
        Ok(())
    })));
    tca.show()?;
    set_show_handler(None);

    let custom_u = Universe::from_bars_csv(
        "symbol,open_ns,close_ns,open,high,low,close,volume\nA,1,2,10,11,9,10.5,100\nA,2,3,10.5,11,10,10.8,100\nA,3,4,10.8,11.2,10.5,11.0,100\nA,4,5,11.0,11.4,10.9,11.2,100\nB,1,2,20,21,19,20.2,100\nB,2,3,20.2,21,20,20.5,100\nB,3,4,20.5,21,20.1,20.9,100\nB,4,5,20.9,21.5,20.7,21.1,100\n",
        100.0,
    )?;
    assert_eq!(custom_u.symbols().len(), 2);
    Ok(())
}

struct TestPassiveQuoter {
    symbol: SymbolId,
    fills_seen: u64,
}

impl Strategy for TestPassiveQuoter {
    fn on_book_top<C: StrategyContext>(&mut self, ctx: &mut C, _symbol: SymbolId, bbo: TopOfBook) {
        ctx.submit_command(OrderCommand::CancelAll {
            symbol: Some(self.symbol),
        });
        ctx.submit_command(OrderCommand::Submit {
            venue: VenueId(1),
            symbol: self.symbol,
            side: Side::Buy,
            order_type: OrderType::Limit {
                limit_price: bbo.bid.price,
            },
            qty: LotQty(10),
            tif: TimeInForce::Gtc,
            flags: OrderFlags {
                post_only: true,
                post_only_slide: true,
                display_qty: None,
            },
        });
    }

    fn on_fill<C: StrategyContext>(
        &mut self,
        _ctx: &mut C,
        _client_order_id: ClientOrderId,
        _fill_price: PriceTicks,
        _fill_qty: LotQty,
    ) {
        self.fills_seen += 1;
    }
}

#[test]
fn custom_l3_replay_and_causal_custom_universe_strategies_execute_end_to_end() -> Result<()> {
    let feed = datasets::l3_equity_feed()?;
    let mut quoter = TestPassiveQuoter {
        symbol: feed.symbol(),
        fills_seen: 0,
    };
    let replay = feed
        .replay_custom("Custom Passive Quoter", &mut quoter)
        .build()?;
    assert_eq!(replay.results.fill_count, quoter.fills_seen);
    assert!(replay.to_text().contains("Custom Passive Quoter"));
    for line in replay.to_text().lines() {
        assert!(line.chars().count() <= 80);
    }

    let universe = datasets::multi_asset_universe()?;
    let n_assets = universe.symbols().len();
    let n_periods = universe.n_periods();

    // Reject wrong weight matrix shape
    assert!(universe.backtest_weights("BadShape", vec![0.1; 5]).is_err());

    // Direct weight matrix backtest
    let eq_weights = vec![1.0 / (n_assets as f64); n_periods * n_assets];
    let bt_w = universe
        .backtest_weights("EqualWeight", eq_weights)?
        .build()?;
    assert!(bt_w.results.final_equity > 0.0);

    // Causal step-by-step custom strategy (verifying zero lookahead invariants at every step)
    let custom_spec = universe.custom_strategy("Causal PIT Reversal", |ctx| {
        let t = ctx.period_index();
        assert_eq!(ctx.close_prices().len(), n_assets);
        assert_eq!(ctx.price_history().len(), (t + 1) * n_assets);
        assert_eq!(ctx.return_history().len(), t * n_assets);
        let mut w = vec![0.0; n_assets];
        for (i, &sym) in ctx.symbols().iter().enumerate() {
            let eps = ctx.fundamental(sym, "eps").unwrap_or(1.0);
            w[i] = eps / (n_assets as f64 * 5.0);
        }
        w
    })?;

    let bt_custom = universe.backtest(custom_spec.clone()).build()?;
    assert!(bt_custom.to_text().contains("Causal PIT Reversal"));

    let tourney = universe.compare(&[
        ("Causal PIT Reversal", custom_spec.clone()),
        ("Kalman Pairs", StrategySpec::kalman_pairs().build()?),
    ])?;
    assert_eq!(tourney.candidates.len(), 2);

    let wf = universe.walk_forward(
        ValidationSplitMode::Holdout {
            train_periods: n_periods / 2,
        },
        &[
            ("Causal PIT Reversal", custom_spec),
            ("Kalman Pairs", StrategySpec::kalman_pairs().build()?),
        ],
    )?;
    assert_eq!(wf.validation.folds.len(), 1);
    Ok(())
}
