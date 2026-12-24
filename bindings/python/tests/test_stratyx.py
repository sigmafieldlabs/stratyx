"""End-to-end runtime test suite for the Stratyx Python package (`PyO3` ABI3)."""

from __future__ import annotations

import pytest
import stratyx as sx


def test_version_and_l3_replay_outcome_display_and_buffers() -> None:
    assert sx.version() == "0.1.0"

    captured_html: list[str] = []
    sx.set_show_handler(captured_html.append)
    try:
        feed = sx.datasets.l3_equity_feed()
        assert feed.symbol == "AAPL"
        assert feed.event_count() >= 10

        bars = feed.resample({"Volume": {"lots_per_bar": 250}})
        assert len(bars) >= 1

        run = feed.replay(
            sx.Strategy.avellaneda_stoikov(quote_lots=20, max_inventory_lots=200),
            sx.RiskPolicy.create(max_order_lots=250, max_position_lots=1_000),
        )
        assert run.fill_count >= 0
        assert len(memoryview(run.mid_prices)) >= 1
        blotter = str(run)
        assert all(len(line) <= 80 for line in blotter.splitlines())
        assert "<!DOCTYPE html>" in run._repr_html_()
        run.show()
        assert len(captured_html) == 1 and "<svg" in captured_html[0]
    finally:
        sx.set_show_handler(None)


def test_execution_frontier_and_coupled_cross_impact_basket() -> None:
    feed = sx.datasets.l3_equity_feed()
    mandate = sx.OrderMandate.buy("AAPL", 50_000.0, horizon_minutes=30.0, slices=10, arrival_price=185.0)
    cmp_out = feed.compare_execution(
        mandate,
        [
            sx.ExecMethod.twap(),
            sx.ExecMethod.vwap(1.2),
            sx.ExecMethod.almgren_chriss(1e-4),
            sx.ExecMethod.obizhaeva_wang(0.15),
        ],
    )
    assert len(cmp_out.trajectories) == 4
    assert "<svg" in cmp_out.to_html()

    basket = sx.OrderMandate.solve_basket(
        ["NVDA", "SPY"],
        initial_quantities=[10_000.0, 0.0],
        temp_impact_matrix=[0.05, 0.0, 0.0, 0.0005],
        covariance_matrix=[0.040, 0.036, 0.036, 0.040],
        horizon_sec=1_800.0,
        steps=10,
        risk_aversion=1e-4,
    )
    assert basket.n_assets == 2
    assert basket.expected_impact_cost > 0.0
    # Dynamic cross-hedging: SPY interior inventory goes negative to hedge NVDA!
    inv = list(basket.inventory_matrix)
    assert inv[3 * 2 + 1] < -200.0


def test_universe_tournament_walk_forward_and_tca() -> None:
    univ = sx.datasets.multi_asset_universe()
    assert len(univ.symbols()) == 5
    assert "SPY" in univ.benchmark_names()

    bt = univ.backtest(sx.Strategy.modular_pipeline(momentum_lookback=20), benchmark="SPY")
    assert bt.risk_metrics is not None
    html = bt.to_html()
    assert "Underwater Drawdown" in html
    assert "Monthly Net Returns Matrix" in html
    assert "SPY" in html

    bt_ew = univ.backtest(sx.Strategy.trend_carry(lookback_bars=20), benchmark="equal_weight")
    assert "1/N Universe B&amp;H" in bt_ew.to_html()
    assert "1/N Universe B&H" in str(bt_ew)

    tournament = univ.compare(
        [
            ("Kalman Pairs", sx.Strategy.kalman_pairs()),
            ("TSMOM + Carry", sx.Strategy.trend_carry(lookback_bars=4)),
            ("PIT EPS L/S", sx.Strategy.pit_factor("eps")),
        ]
    )
    assert len(tournament.candidates) == 3
    assert tournament.pbo is not None

    wf = univ.walk_forward(
        [
            ("Kalman Pairs", sx.Strategy.kalman_pairs()),
            ("TSMOM + Carry", sx.Strategy.trend_carry(lookback_bars=4)),
        ],
        train_periods=univ.n_periods // 2,
    )
    assert len(wf.folds) == 1
    assert "WALK-FORWARD" in str(wf)

    tca_out = sx.datasets.sample_fills_tca()
    assert len(tca_out.venue_scorecards) == 4
    assert "IEX_DARK" in tca_out.to_html()


def test_tabular_ingestion_econometrics_options_and_multi_issue_validation() -> None:
    # Tabular row-dict ingestion (`from_dataframe` protocol)
    fills_rows = [
        {
            "fill_ns": 1_000,
            "venue": "IEX_DARK",
            "symbol": "AAPL",
            "side": "Buy",
            "qty": 100.0,
            "fill_price": 185.00,
            "mid_at_fill": 185.01,
            "mid_plus_1s": 185.04,
            "fee_cash": 0.09,
        }
    ]
    tca_df = sx.Tca.from_dataframe(fills_rows)
    assert len(tca_df.venue_scorecards) == 1

    # Hawkes MLE + American BAW + SVI smile + Risk metrics
    arrivals = []
    for c in range(25):
        b = c * 1_000_000_000
        arrivals.extend([b, b + 5_000_000, b + 14_000_000])
    hk = sx.fit_hawkes(arrivals)
    assert 0.25 < hk["branching_ratio"] < 0.995

    amer_put = sx.american_option_baw(
        is_call=False,
        spot=100.0,
        strike=105.0,
        time_to_expiry_years=0.5,
        vol=0.25,
        rate=0.05,
    )
    assert amer_put >= 5.0

    vols = sx.calibrate_svi_smile(
        10_000.0,
        0.25,
        [(9_000.0, 0.25), (9_500.0, 0.22), (10_000.0, 0.20), (10_500.0, 0.19), (11_000.0, 0.195)],
        [9_500.0, 10_000.0, 10_500.0],
    )
    assert abs(float(vols[1]) - 0.20) < 0.03

    rm = sx.portfolio_risk_metrics([0.01, -0.004, 0.008, 0.006, -0.002, 0.011])
    assert rm["sharpe_ratio"] > 1.0

    # Multi-issue ValidationError.issues check
    bad_csv = (
        "ts_ns,action,symbol,order_id,side,price,qty\n"
        "not_a_ts,add,AAPL,1,Buy,185.0,100\n"
        "2000,unknown_act,AAPL,2,Buy,185.0,100\n"
    )
    with pytest.raises(sx.ValidationError) as exc_info:
        sx.Feed.from_l3_csv(bad_csv)
    assert len(exc_info.value.issues) >= 2


def test_johansen_cointegration_and_almgren_chriss_buffers() -> None:
    import math

    n_periods = 60
    series: list[float] = []
    f = 100.0
    for t in range(n_periods):
        f += ((t % 5) - 2) * 0.35
        series.extend([f + math.sin(t * 0.7) * 0.2, 0.5 * f + 15.0 + math.cos(t * 0.9) * 0.2])
    joh = sx.fit_johansen(n_periods, 2, series, ar_diff_lags=1)
    assert len(joh["trace_stats"]) == 2
    assert len(joh["dominant_weights"]) == 2

    sched = sx.almgren_chriss_schedule(50_000.0, 1800.0, 8, 0.02, 2.5e-6, 1e-4)
    assert len(memoryview(sched)) == 9


def test_rolling_and_anchored_walk_forward_and_johansen_strategy() -> None:
    univ = sx.datasets.multi_asset_universe()
    cands = [
        ("Johansen Basket", sx.Strategy.johansen_basket(lookback_bars=14)),
        ("Kalman Pairs", sx.Strategy.kalman_pairs()),
    ]
    rolling = univ.walk_forward(cands, train_periods=16, test_periods=6, anchored=False)
    anchored = univ.walk_forward(cands, train_periods=16, test_periods=6, anchored=True)
    assert len(rolling.folds) >= 2
    assert len(anchored.folds) >= 2
    assert len(memoryview(rolling.oos_equity_curve)) >= 2


def test_feed_from_bars_csv_and_universe_from_dataframe() -> None:
    bars_csv = (
        "symbol,open_ns,close_ns,open,high,low,close,volume\n"
        "AAPL,10,20,185.0,186.0,184.5,185.5,1000\n"
        "AAPL,20,30,185.5,187.0,185.0,186.5,1200\n"
    )
    feed = sx.Feed.from_bars_csv(bars_csv, price_scale=100.0)
    assert feed.symbol == "AAPL"
    assert feed.event_count() == 0

    rows = [
        {"symbol": "A", "open_ns": 1, "close_ns": 2, "open": 10.0, "high": 11.0, "low": 9.5, "close": 10.5, "volume": 500},
        {"symbol": "A", "open_ns": 2, "close_ns": 3, "open": 10.5, "high": 11.2, "low": 10.1, "close": 10.9, "volume": 600},
        {"symbol": "A", "open_ns": 3, "close_ns": 4, "open": 10.9, "high": 11.5, "low": 10.6, "close": 11.2, "volume": 550},
        {"symbol": "A", "open_ns": 4, "close_ns": 5, "open": 11.2, "high": 11.6, "low": 11.0, "close": 11.4, "volume": 520},
        {"symbol": "B", "open_ns": 1, "close_ns": 2, "open": 20.0, "high": 21.0, "low": 19.5, "close": 20.4, "volume": 500},
        {"symbol": "B", "open_ns": 2, "close_ns": 3, "open": 20.4, "high": 21.2, "low": 20.1, "close": 20.7, "volume": 600},
        {"symbol": "B", "open_ns": 3, "close_ns": 4, "open": 20.7, "high": 21.5, "low": 20.3, "close": 21.1, "volume": 550},
        {"symbol": "B", "open_ns": 4, "close_ns": 5, "open": 21.1, "high": 21.8, "low": 20.9, "close": 21.5, "volume": 580},
    ]
    u = sx.Universe.from_dataframe(rows)
    assert u.symbols() == ["A", "B"]


def test_direct_perold_tca_dict_and_render_tearsheet() -> None:
    breakdown = sx.Tca.evaluate(
        {
            "side": "Buy",
            "target_qty": 2_000.0,
            "executed_qty": 1_800.0,
            "decision_price": 100.0,
            "arrival_price": 100.10,
            "avg_fill_price": 100.25,
            "horizon_close_price": 100.50,
            "explicit_fees_cash": 12.0,
        }
    )
    assert breakdown["total_shortfall_bps"] > 0.0

    rep = sx.render_tearsheet(
        {
            "title": "Python Custom Tearsheet",
            "sharpe_ratio": 2.4,
            "deflated_sharpe_prob": 0.96,
            "max_drawdown_pct": 2.8,
            "fill_count": 90,
            "tca": None,
            "equity_curve": [100.0, 102.0, 104.5],
        }
    )
    assert "Python Custom Tearsheet" in rep.text()


def test_generated_json_schemas_validate_python_strategy_and_mandate_dicts() -> None:
    import json
    from pathlib import Path
    import jsonschema

    repo_root = Path(__file__).resolve().parents[3]
    strat_schema = json.loads((repo_root / "schema" / "strategy-spec.schema.json").read_text())
    mandate_schema = json.loads((repo_root / "schema" / "order-mandate.schema.json").read_text())

    for spec in [
        sx.Strategy.avellaneda_stoikov(),
        sx.Strategy.glft(),
        sx.Strategy.kalman_pairs(),
        sx.Strategy.johansen_basket(),
        sx.Strategy.trend_carry(),
        sx.Strategy.pit_factor("eps"),
        sx.Strategy.modular_pipeline(),
        sx.Strategy.custom_weights("CustomWeights", [[0.25, -0.25], [0.25, -0.25]]),
    ]:
        jsonschema.validate(instance=spec, schema=strat_schema)

    jsonschema.validate(
        instance=sx.OrderMandate.buy("AAPL", 10_000.0),
        schema=mandate_schema,
    )


def test_custom_event_driven_l3_replay_and_causal_universe_strategies() -> None:
    feed = sx.datasets.l3_equity_feed()

    # 1. Stateless Python callable `(ctx, bbo)`
    def microprice_quoter(ctx: sx.ReplayContext, bbo: sx.Bbo) -> None:
        ctx.cancel_all()
        if bbo.imbalance >= -0.5 and ctx.inventory_lots < 100:
            ctx.buy_limit(bbo.bid, 15, post_only=True, post_only_slide=True)
        if bbo.imbalance <= 0.5 and ctx.inventory_lots > -100:
            ctx.sell_limit(bbo.ask, 15, post_only=True, post_only_slide=True)

    out_fn = feed.replay_custom("Python Callable Quoter", microprice_quoter)
    assert "Python Callable Quoter" in str(out_fn)
    assert len(memoryview(out_fn.mid_prices)) >= 1

    # 2. Stateful Python class with `.on_book_top` and `.on_fill`
    class StatefulSniper:
        def __init__(self) -> None:
            self.fills_observed = 0

        def on_book_top(self, ctx: sx.ReplayContext, bbo: sx.Bbo) -> None:
            if self.fills_observed == 0 and bbo.ask_qty > 0:
                ctx.buy_market(5)

        def on_fill(self, order_id: int, side: str, price: float, qty: int) -> None:
            assert order_id >= 1
            assert side in ("Buy", "Sell")
            assert price > 0.0 and qty > 0
            self.fills_observed += 1

    sniper = StatefulSniper()
    out_cls = feed.replay_custom("Python Stateful Sniper", sniper)
    assert out_cls.fill_count == sniper.fills_observed >= 1

    # 3. Exceptions inside Python callbacks propagate cleanly
    def broken_cb(_ctx: sx.ReplayContext, _bbo: sx.Bbo) -> None:
        raise RuntimeError("boom inside custom strategy")

    with pytest.raises(RuntimeError, match="boom inside custom strategy"):
        feed.replay_custom("Broken", broken_cb)

    # 4. Custom multi-asset weights & zero-lookahead causal step callback
    univ = sx.datasets.multi_asset_universe()
    n_assets = len(univ.symbols())
    T = univ.n_periods

    weights_2d = [[1.0 / n_assets] * n_assets for _ in range(T)]
    bt_w = univ.backtest_weights("Python Equal Weight", weights_2d)
    assert bt_w.final_equity > 0.0

    with pytest.raises(sx.ValidationError) as shape_err:
        univ.backtest_weights("BadShape", [0.25, 0.25])
    assert shape_err.value.issues[0]["path"] == "custom_weights.shape"

    def causal_pit_step(ctx: sx.BarStepContext) -> list[float]:
        assert len(ctx.symbols) == n_assets
        # Verify strict causal zero-lookahead window lengths
        if hasattr(ctx.price_history, "shape"):
            assert ctx.price_history.shape == (ctx.period_index + 1, n_assets)
            assert ctx.return_history.shape == (ctx.period_index, n_assets)
        else:
            assert len(ctx.price_history) == (ctx.period_index + 1) * n_assets
            assert len(ctx.return_history) == ctx.period_index * n_assets
        scores = [
            (ctx.fundamental(sym, "eps") or 0.0) / max(float(ctx.close_prices[i]), 1.0)
            for i, sym in enumerate(ctx.symbols)
        ]
        mean = sum(scores) / n_assets
        centered = [s - mean for s in scores]
        gross = max(sum(abs(x) for x in centered), 1e-9)
        return [x / gross for x in centered]

    custom_spec = univ.custom_strategy("Python Causal PIT L/S", causal_pit_step)
    bt_custom = univ.backtest_custom("Python Causal PIT L/S", causal_pit_step)
    assert abs(bt_custom.final_equity - univ.backtest(custom_spec).final_equity) < 1e-9

    tourney = univ.compare(
        [
            ("Python Causal PIT L/S", custom_spec),
            ("Kalman Pairs", sx.Strategy.kalman_pairs()),
        ]
    )
    assert len(tourney.candidates) == 2


def test_cross_asset_datasets_amm_templates_mft_and_runner_script() -> None:
    # 1. Four cross-asset feeds & universes
    perp = sx.datasets.l3_crypto_perp_feed()
    assert perp.symbol == "BTCUSDT" and perp.event_count() > 100
    fx = sx.datasets.l3_fx_spot_feed()
    assert fx.symbol == "EURUSD" and fx.event_count() > 100
    macro = sx.datasets.multi_asset_macro_futures_universe()
    assert "ES" in macro.symbols() and macro.n_periods > 100
    rv = sx.datasets.rates_credit_rv_universe()
    assert "SOFR10Y" in rv.symbols() and rv.n_periods > 100

    # 2. 16 canonical strategy templates + Uniswap v3 AMM LVR simulation
    tpls = sx.strategy_templates()
    assert len(tpls) == 16
    amm = sx.simulate_concentrated_amm(
        initial_spot=3500.0,
        fee_whole_bps=5,
        price_lower=3200.0,
        price_upper=3800.0,
        liquidity=250_000.0,
        hedge_band_token0=0.5,
        signed_swaps=[12.0, -35_000.0, 18.0],
    )
    assert amm["lp_fees_earned_quote"] > 0.0
    assert amm["cumulative_lvr_quote"] >= 0.0

    # 3. Unified StrategyScript (`Runner.backtest`) matching Rust `Runner::backtest`
    class ScreenedMlScript(sx.Strategy):
        def initialize(self, ctx: sx.SetupContext) -> None:
            ctx.set_start_date(2024, 1, 1)
            ctx.set_end_date(2025, 12, 31)
            ctx.set_cash(500_000.0)
            ctx.set_execution_model(
                sx.ExecutionModel.cross_margin(5.0).fees_bps(-0.5, 2.0).latency_us(40)
            )
            self.btc = ctx.add_crypto("BTCUSDT", sx.Resolution.Daily, "generic_feed")
            self.fast = ctx.ema(self.btc, 8)
            self.slow = ctx.ema(self.btc, 21)
            self.ml = ctx.add_ml_model(
                self.btc,
                sx.MlModelSpec.walk_forward_ridge_gbdt(
                    ["ofi_zscore", "vpin_50", "frac_diff_close"]
                ),
            )

        def on_data(self, ctx: sx.TradeContext, data: sx.DataSlice) -> None:
            if not self.slow.is_ready:
                return
            boost = 0.15 if (self.ml.is_ready and self.ml.predict_bps(data) > 0.0) else 0.0
            if self.fast.value > self.slow.value:
                ctx.set_holdings(self.btc, 0.35 + boost, sx.Execution.AlmgrenChriss)
            else:
                ctx.liquidate(self.btc)

    run = sx.Runner.backtest(ScreenedMlScript())
    assert run.final_equity > 0.0
    assert "ScreenedMlScript" in run.to_text()
    assert "<svg" in run.to_html()


