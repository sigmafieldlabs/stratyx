---
description: Exchange zero-copy PEP-3118 array buffers with Stratyx out of the box and ingest pandas, Polars, PyArrow or row-dictionary tables into Feed, Universe and Tca.
---

# Work with NumPy, pandas, Polars and Arrow

> [!NOTE]
> These `memoryview` buffer and DataFrame ingestion helpers are specific to the Python `stratyx` package. JavaScript/TypeScript applications use typed `Float64Array` views (`closePricesArray()`, `equityCurveArray()`, `netReturnsArray()`), and Rust applications borrow contiguous `&[f64]` slices directly.

The Python `stratyx` wheel has **zero required runtime dependencies**:

- When `numpy` is **not** installed, numerical vector and matrix accessors (`Universe.close_prices()`, `Universe.period_returns()`, `BacktestOutcome.equity_curve`, `BacktestOutcome.net_returns`, `ReplayOutcome.mid_prices`, and `almgren_chriss_schedule(...)`) return standard-library `array('d')` buffers exposing the C-contiguous **PEP 3118** buffer protocol (`8`-byte IEEE-754 `float64`, format `'d'`).
- When `numpy` **is** installed in the environment, those exact same methods automatically return zero-copy-initialized `numpy.ndarray` (`dtype=float64`) tensors—reshaped to `(n_periods + 1, n_assets)` for `close_prices()` and `(n_periods, n_assets)` for `period_returns()`.

## Inspect and pass PEP-3118 `float64` buffers

Using `memoryview(buf).cast("B").cast("d")` works identically whether `buf` is a zero-dependency 1D `array('d')` or a 2D C-contiguous `numpy.ndarray`, and `Universe.backtest_weights` accepts any 1D/2D buffer or `ndarray` directly.

[zero-copy-buffers.py](../../examples/work-with-numpy-pandas-and-polars/zero-copy-buffers.py)

Across the `5`-asset (`AAPL`, `AMZN`, `JPM`, `MSFT`, `NVDA`), `1,043`-period bundled universe, `period_returns()` exposes `5,215` contiguous `8`-byte doubles (`41,720` bytes total). Feeding an equal-weight `array('d')` buffer back into `backtest_weights` compounds to `$2,283,764.51` (`1.44` Sharpe), while `almgren_chriss_schedule` emits the `6`-point hyperbolic remaining-inventory trajectory (`50,000` shares stepping down through `38,808`, `28,422`, `18,626`, `9,217`, to `0`) in the same PEP-3118 layout.

## Ingest `pandas`, `Polars`, `PyArrow` or row-dict tables

Three tabular constructors accept a `pandas.DataFrame`, a `polars.DataFrame`, a `pyarrow.Table`, or a zero-dependency sequence of Python row dictionaries without requiring glue adapters:

| Constructor | Required columns |
| --- | --- |
| `Feed.from_l3_dataframe(table, price_scale=100.0)` | `ts_ns`, `action`, `symbol`, `order_id`, `side`, `price`, `qty` |
| `Universe.from_dataframe(bars_table, *, fundamentals_table=None)` | Bars: `symbol`, `open_ns`, `close_ns`, `open`, `high`, `low`, `close`, `volume`<br>PIT fundamentals: `symbol`, `period_end_ns`, `known_at_ns`, `metric`, `value` |
| `Tca.from_dataframe(fills_table, *, target_qty=None, benchmarks=None)` | `fill_ns`, `venue`, `symbol`, `side`, `qty`, `fill_price`, `mid_at_fill`, `mid_plus_1s`, `fee_cash` |

When `pandas`, `polars`, or `pyarrow` are present in your research environment, pass their native table objects directly:

```python
import pandas as pd
import polars as pl
from stratyx import Feed, Tca, Universe

# pandas DataFrames
feed = Feed.from_l3_dataframe(pd.read_parquet("aapl_mbo.parquet"), price_scale=100.0)

# Polars DataFrames with Point-in-Time SEC filing timestamps (known_at_ns >= period_end_ns)
bars_pl = pl.read_parquet("equities_ohlcv.parquet")
pit_pl = pl.read_parquet("sec_10q_pit.parquet")
universe = Universe.from_dataframe(bars_pl, fundamentals_table=pit_pl)

# PyArrow Tables for post-trade MiFID II execution blotters
tca = Tca.from_dataframe(fills_arrow_table, target_qty=25_000.0)
```

Because the dispatcher falls back cleanly to standard Python row mappings when DataFrame libraries are absent, the exact same ingestion pipeline runs in lightweight zero-dependency containers and Pyodide sandboxes:

[tabular-ingestion.py](../../examples/work-with-numpy-pandas-and-polars/tabular-ingestion.py)

All three constructors run Stratyx's full domain validator before constructing native handles: `Feed.from_l3_dataframe` parses the `3` atomic `AAPL` book events, `Universe.from_dataframe` aligns the `5` return periods across `AAPL` and `MSFT` while gating `eps` disclosures (`6.45` vs `2.95`) by `known_at_ns <= close_ns` (`$1,018,513.64` final equity), and `Tca.from_dataframe` attributes `1.21` bps (`$22.40`) of Perold Implementation Shortfall across `IEX_DARK` and `NASDAQ`.
