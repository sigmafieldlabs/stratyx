<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/sigmafieldlabs/stratyx/main/docs/assets/stratyx-logo-dark.png">
  <img src="https://raw.githubusercontent.com/sigmafieldlabs/stratyx/main/docs/assets/stratyx-logo.png" alt="Stratyx" width="420">
</picture>

[![PyPI](https://img.shields.io/pypi/v/stratyx)](https://pypi.org/project/stratyx/)
[![Python 3.10+](https://img.shields.io/badge/python-3.10%2B-blue)](https://pypi.org/project/stratyx/)
[![CI](https://github.com/sigmafieldlabs/stratyx/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/sigmafieldlabs/stratyx/actions/workflows/ci.yml)
[![Licence](https://img.shields.io/badge/licence-MIT%20OR%20Apache--2.0-blue)](#contributing-and-licence)
[![Homepage](https://img.shields.io/badge/homepage-sigmafield.app-0b7a75)](https://sigmafield.app/libraries/stratyx)

Stratyx is an institutional algorithmic trading and market-microstructure engine
written in Rust, exposed here as a typed `PyO3` (`abi3-py310`) package that
releases the Python GIL across Level-3 order-book replays, multi-asset backtest
tournaments, walk-forward optimizations, optimal execution solvers, and
post-trade TCA audits.

```sh
pip install stratyx            # zero required runtime dependencies
pip install "stratyx[numpy]"   # NumPy ndarray trajectory returns
pip install "stratyx[polars]"  # Polars & PyArrow tabular workflows
```

When `numpy` is installed, equity curves, L3 mid/inventory trajectories, and
coupled basket execution matrices return directly as `numpy.ndarray`; without
it, vectors use standard-library PEP 3118 `array('d')` buffers
(`memoryview(x).format == 'd'`). `Feed.from_l3_dataframe`,
`Universe.from_dataframe`, and `Tca.from_dataframe` accept `polars.DataFrame`,
`pandas.DataFrame`, `pyarrow.Table`, or iterables of row dicts without forcing a
hard dataframe dependency.

**Sample reports**, built by the programs below from the bundled datasets:
[backtest](https://sigmafieldlabs.github.io/stratyx/reports/backtest.html) ·
[l3-backtest](https://sigmafieldlabs.github.io/stratyx/reports/l3-backtest.html) ·
[tournament](https://sigmafieldlabs.github.io/stratyx/reports/tournament.html) ·
[walk-forward](https://sigmafieldlabs.github.io/stratyx/reports/walk-forward.html) ·
[execution](https://sigmafieldlabs.github.io/stratyx/reports/execution.html) ·
[tca](https://sigmafieldlabs.github.io/stratyx/reports/tca.html)

## L3 market making and optimal execution

Replay a Level-3 Market-By-Order (`MBO`) feed—from CSV, DataFrame, framed
`Databento DBN v2` (`.dbn` / `.dbn.zst`), or Apache `Parquet`—under SEC Rule
15c3-5 / MiFID II pre-trade risk limits, then compare single-asset execution
algorithms and coupled cross-impact matrix Almgren–Chriss baskets:

```python
import stratyx as sx

feed = sx.datasets.l3_equity_feed()

replay = feed.replay(
    sx.Strategy.avellaneda_stoikov(quote_lots=20, max_inventory_lots=200),
    sx.RiskPolicy.create(max_order_lots=250, max_position_lots=1_000),
)
print(replay)   # deterministic 80-column desk blotter
replay.show()   # self-contained light/dark HTML5 + inline-SVG tearsheet

mandate = sx.OrderMandate.buy(
    "AAPL",
    50_000.0,
    horizon_minutes=30.0,
    slices=10,
    arrival_price=185.0,
)
frontier = feed.compare_execution(
    mandate,
    [
        sx.ExecMethod.twap(),
        sx.ExecMethod.vwap(1.2),
        sx.ExecMethod.almgren_chriss(1e-4),
        sx.ExecMethod.obizhaeva_wang(0.15),
    ],
)

basket = sx.OrderMandate.solve_basket(
    ["NVDA", "SPY"],
    initial_quantities=[10_000.0, 0.0],
    temp_impact_matrix=[0.05, 0.0, 0.0, 0.0005],
    covariance_matrix=[0.040, 0.036, 0.036, 0.040],
    horizon_sec=1_800.0,
    steps=10,
    risk_aversion=1e-4,
)
basket.show()
```

Every workflow returns a typed frozen dataclass outcome (`ReplayOutcome`,
`ExecutionOutcome`, `BasketExecutionOutcome`, `BacktestOutcome`,
`TournamentOutcome`, `WalkForwardOutcome`, `TcaOutcome`): `print(outcome)`
prints an 80-column desk blotter, evaluating an outcome in Jupyter renders its
light/dark inline-SVG HTML5 tearsheet automatically via `_repr_html_()`, and
`sx.set_show_handler(fn)` customizes `.show()` in web apps or notebooks. Invalid
inputs raise `sx.ValidationError` carrying all field violations in `err.issues`.

## Alpha tournaments, walk-forward validation and post-trade TCA

Run multi-strategy tournaments with Deflated Sharpe Ratio (`DSR`) and
Combinatorially Symmetric Cross-Validation (`CSCV / PBO`), zero-lookahead
walk-forward validation, and Perold 4-part Implementation Shortfall + MiFID II
venue scorecards:

```python
import stratyx as sx

universe = sx.datasets.multi_asset_universe()

backtest = universe.backtest(sx.Strategy.modular_pipeline(momentum_lookback=3))
print(backtest.risk_metrics["historical_cvar_99"], backtest.risk_metrics["sortino_ratio"])

candidates = [
    ("Kalman Pairs", sx.Strategy.kalman_pairs()),
    ("Johansen VECM", sx.Strategy.johansen_basket(lookback_bars=14)),
    ("TSMOM + Carry", sx.Strategy.trend_carry(lookback_bars=4)),
    ("PIT EPS L/S", sx.Strategy.pit_factor("eps")),
]
tournament = universe.compare(candidates)
walk_forward = universe.walk_forward(
    candidates,
    train_periods=16,
    test_periods=6,
)
walk_forward.show()

tca = sx.Tca.from_fills_csv(sx.datasets.file("multi_venue_fills.csv"))
tca.show()
```

Top-level quantitative kernels—`sx.fit_johansen(...)`, `sx.fit_hawkes(...)`,
`sx.american_option_baw(...)`, `sx.calibrate_svi_smile(...)`,
`sx.almgren_chriss_schedule(...)`, and `sx.portfolio_risk_metrics(...)`—expose
Stratyx's econometrics, derivatives, execution, and tail-risk solvers directly.

## Custom strategies (event-driven L3 and causal / NumPy backtests)

Author custom event-driven L3 strategies in Python with `feed.replay_custom`
(passing either a `(ctx, bbo)` callable or a stateful object implementing
`.on_book_top(ctx, bbo)` and optional `.on_fill(order_id, side, price, qty)`),
or build zero-lookahead multi-asset strategies via `universe.custom_strategy` /
`universe.backtest_weights` (accepting 2D `numpy.ndarray` weight matrices) that
plug directly into `universe.compare` (`DSR` & `CSCV / PBO`) and
`universe.walk_forward`:

```python
import stratyx as sx

# 1. Event-driven custom L3 strategy inside the queue-aware FIFO simulator
feed = sx.datasets.l3_equity_feed()

def imbalance_maker(ctx: sx.ReplayContext, bbo: sx.Bbo) -> None:
    ctx.cancel_all()
    if bbo.imbalance > -0.35 and ctx.inventory_lots < 150:
        ctx.buy_limit(bbo.bid, 20, post_only=True, post_only_slide=True)
    if bbo.imbalance < 0.35 and ctx.inventory_lots > -150:
        ctx.sell_limit(bbo.ask, 20, post_only=True, post_only_slide=True)

custom_l3 = feed.replay_custom("Custom Imbalance Maker", imbalance_maker)
print(custom_l3)

# 2. Causal zero-lookahead multi-asset strategy entering a DSR & CSCV/PBO tournament
universe = sx.datasets.multi_asset_universe()

def pit_value_reversal(ctx: sx.BarStepContext) -> list[float]:
    n = ctx.n_assets
    scores = [
        (ctx.fundamental(sym, "eps") or 0.0) / max(float(ctx.close_prices[i]), 1.0)
        for i, sym in enumerate(ctx.symbols)
    ]
    mean = sum(scores) / n
    centered = [s - mean for s in scores]
    gross = max(sum(abs(x) for x in centered), 1e-9)
    return [x / gross for x in centered]

custom_alpha = universe.custom_strategy("PIT Value L/S", pit_value_reversal)
tournament = universe.compare(
    [
        ("Custom PIT Value L/S", custom_alpha),
        ("Kalman Pairs", sx.Strategy.kalman_pairs()),
        ("Johansen VECM", sx.Strategy.johansen_basket(lookback_bars=14)),
    ]
)
tournament.show()
```

For production paper and live execution across `Databento`, `Alpaca`,
`Interactive Brokers`, `Binance`, `Deribit`, `Hyperliquid` (`EIP-712`),
`Alloy EVM / Uniswap v3` (`EIP-1559`), and `FIX 4.2/4.4`, deploy via the native
Rust `stratyx` OEMS (`LiveEngineRunner`).

## What is included

- **L3 order books & microstructure:** 65,536-tick bitmap + intrusive `OrderSlab`
  L3 book, `FIFO` and `CME Pro-Rata + Top` matching, contingent stop/trailing
  triggers, `Post-Only` 1-tick sliding, `NYSE`/`CME`/`Eurex`/`LSE`/`FX`/`Crypto`
  calendars, `LULD` bands, `Reg SHO` circuit breakers, and 9 bar clocks
  (`Time`, `Tick`, `Volume`, `Dollar`, `Imbalance`, `Run`)
- **Data ingestion:** CSV, `DataFrame`/`PyArrow`, framed `Databento DBN v2`
  (`.dbn` and `.dbn.zst`), Apache `Parquet`, and `known_at_ns`-gated
  Point-in-Time fundamentals
- **Econometrics, options & DeFi:** `Kalman` dynamic pairs, `Johansen` ($N \ge 2$)
  VECM cointegration, Ozaki $O(N)$ `Hawkes` MLE, `tract-onnx` `ONNX` inference,
  Gatheral Raw-`SVI` smile calibration, `Black-76` & American `BAW` options,
  and concentrated `Uniswap v3/v4` AMM + `LVR` modeling
- **Execution, risk & TCA:** single-asset & coupled cross-impact matrix
  `Almgren–Chriss`, `Obizhaeva–Wang`, `TWAP`, U-shape `VWAP`, `POV`, SEC 15c3-5
  / MiFID II `RiskPolicy`, `Rayon`-parallel `RollingWalkForward` /
  `AnchoredWalkForward`, `PSR`/`DSR`/`CSCV-PBO`, `Sortino`/`Calmar`/`VaR`/`CVaR`
  / `Cornish-Fisher VaR`, and Perold 4-part TCA + MiFID II venue scorecards

## Documentation

[Repository](https://github.com/sigmafieldlabs/stratyx) ·
[Architecture](https://github.com/sigmafieldlabs/stratyx/blob/main/ARCHITECTURE.md) ·
[Module map](https://github.com/sigmafieldlabs/stratyx/blob/main/docs/02-module-map.md) ·
[Testing](https://github.com/sigmafieldlabs/stratyx/blob/main/docs/03-testing.md) ·
[JSON Schemas](https://github.com/sigmafieldlabs/stratyx/tree/main/schema)

## Contributing and licence

Licensed under either of the
[Apache Licence, Version 2.0](https://github.com/sigmafieldlabs/stratyx/blob/main/LICENSE-APACHE)
or the
[MIT Licence](https://github.com/sigmafieldlabs/stratyx/blob/main/LICENSE-MIT),
at your option. Stratyx provides quantitative trading, market-microstructure
simulation, and execution analysis tools only. It is not investment advice.
