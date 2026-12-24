# Data guide

Stratyx ingests four primary streams of market, fundamental, and execution data across Python,
JavaScript/WebAssembly, and Rust:

- **Level-3 Market-By-Order (`MBO`) and Level-2 book event streams** for `Feed`: order-book
  reconstruction, 9-clock bar resampling, and closed-loop queue-position-aware simulation;
- **Multi-symbol `OHLCV` bar series and Point-in-Time (`PIT`) fundamental filings** for `Universe`
  and `MultiAssetEventSimulator`: cross-sectional alpha backtesting, `DSR` / `CSCV-PBO`
  tournaments, and walk-forward validation;
- **Post-trade child-order fill blotters** for `Tca`: Perold 4-component Implementation Shortfall
  waterfalls, adverse-selection markout curves, and `MiFID II` venue scorecards;
- **Binary institutional wire & archival formats**: `Databento DBN` (`MBO`, `MBP-1`, `MBP-10`,
  `Trades`, `OHLCV`), Apache Parquet, `NASDAQ ITCH 5.0` / `MoldUDP64`, `CME SBE`, `FIX 4.2/4.4`,
  and `STRX` CRC32C replay journals.

Every schema enforces **all-at-once domain validation**: malformed rows, non-monotonic timestamps,
negative quantities, or crossed benchmarks are collected into a single `ValidationError` listing
each failing field path (`feed.l3_csv.row[4].price`, `universe.pit_fundamentals.row[2].known_at_ns`)
rather than failing one error at a time.

---

## Bundled zero-I/O datasets

Stratyx compiles nine deterministic, zero-network datasets directly into the native binary and the
WebAssembly module so every guide and test runs offline with bit-identical inputs:

| Dataset (`Python` / `Rust` / `JS`) | Returns | Coverage |
| --- | --- | --- |
| `datasets.l3_equity_feed()` / `l3EquityFeed()` | `Feed` | Intraday `AAPL` Level-3 `MBO` session (`608` events starting `2026-10-15T13:30:00Z`, `$0.01` ticks around `$185.04`) |
| `datasets.l3_crypto_perp_feed()` / `l3CryptoPerpFeed()` | `Feed` | 24/7 `BTCUSDT` perpetual futures Level-3 `MBO` session (`$0.10` ticks around `$68,450.0`) |
| `datasets.l3_fx_spot_feed()` / `l3FxSpotFeed()` | `Feed` | Institutional `EURUSD` FX ECN Level-3 session (`0.1`-pip `$0.00001` ticks around `1.08450`) |
| `datasets.multi_asset_universe()` / `multiAssetUniverse()` | `Universe` | 4-year daily (`2023-01-03` .. `2026-12-31`, `1,043` NYSE weekday bars) across `AAPL`, `AMZN`, `JPM`, `MSFT`, `NVDA`, pre-attached `SPY` benchmark, and SEC filing-lagged `PIT` `eps` disclosures |
| `datasets.multi_asset_macro_futures_universe()` / `multiAssetMacroFuturesUniverse()` | `Universe` | 3-year daily multi-product CTA futures universe spanning `ES` (S&P 500), `ZN` (10Y Treasury), `E6` (Euro FX), `GC` (Gold), and `CL` (WTI Crude) |
| `datasets.rates_credit_rv_universe()` / `ratesCreditRvUniverse()` | `Universe` | Fixed-income rates & corporate credit relative-value universe (`UST2Y`, `UST10Y`, `SOFR10Y`, `CDXIG`, `IGCORP`) with mean-reverting swap-spread and CDS-bond basis dislocations |
| `datasets::eth_usdc_amm_pool()` *(Rust)* & `simulate_concentrated_amm(...)` | `ConcentratedAmmPool` / dict | `ETH/USDC` 5-bps concentrated-liquidity `Uniswap v3` pool seeded at `$3,500` |
| `datasets.execution_mandate()` / `executionMandate()` | `OrderMandate` | `50,000`-share `AAPL` institutional buy mandate over a 30-minute, 10-slice execution horizon |
| `datasets.sample_fills_tca()` / `sampleFillsTca()` | `TcaOutcome` / `TcaRun` | Multi-venue child fills (`IEX_DARK`, `EDGX_INV`, `NASDAQ`, `BATS_LIT`) evaluated against Decision (`$185.00`), Arrival (`$185.02`), and Close (`$185.06`) benchmarks |

Raw CSV fixtures can also be inspected directly via `datasets.file(name)` for `"aapl_l3.csv"`,
`"multi_venue_fills.csv"`, and `"pit_fundamentals.csv"`.

---

## Level-3 Market-By-Order CSV (`Feed.from_l3_csv`)

Each row represents a single atomic order-book message scaled into exact `i64` `PriceTicks` using
`price_scale` (`100.0` for `$0.01` equity ticks, `10.0` for `$0.10` BTC ticks, `100_000.0` for
`0.1`-pip FX ticks):

| Column | Type | Meaning |
| --- | --- | --- |
| `ts_ns` | `u64` | Exchange event timestamp in Unix epoch nanoseconds (non-decreasing) |
| `action` | `add` · `cancel` · `execute` · `modify` · `clear` | Order-book state transition |
| `symbol` | ASCII (`<= 15` bytes) | Stack-allocated `SymbolId` ticker (`AAPL`, `BTCUSDT`, `ESZ6`) |
| `order_id` | `u64` | Venue Market-By-Order resting order identifier |
| `side` | `Buy` · `Sell` | Resting order side on `add`/`cancel`; aggressor trade side on `execute` |
| `price` | decimal `> 0` | Limit or execution price (`round(price * price_scale)` -> `PriceTicks`) |
| `qty` | integer `> 0` | Whole-lot quantity (`LotQty`) |

In Python, `Feed.from_l3_dataframe(df, price_scale=100.0)` accepts a `pandas.DataFrame`,
`polars.DataFrame`, `pyarrow.Table`, or sequence of row dictionaries with the same columns.

---

## Multi-asset OHLCV bars & Point-in-Time fundamentals (`Universe`)

### OHLCV bar CSV (`Universe.from_bars_csv` / `Feed.from_bars_csv`)

| Column | Type | Constraints |
| --- | --- | --- |
| `symbol` | ASCII (`<= 15` bytes) | Instrument symbol (`AAPL`, `MSFT`, `ES`, `ZN`) |
| `open_ns` | `u64` | Bar interval start timestamp in Unix nanoseconds |
| `close_ns` | `u64` | Bar interval close timestamp (`close_ns >= open_ns`) |
| `open`, `high`, `low`, `close` | decimal `> 0` | Must satisfy `low <= min(open, close)` and `high >= max(open, close)` |
| `volume` | integer `>= 0` | Traded bar volume in lots or shares |

### Point-in-Time (`PIT`) fundamentals CSV

Corporate disclosures must carry **both** the fiscal period end (`period_end_ns`) and the public
regulatory filing timestamp (`known_at_ns >= period_end_ns`). `Universe.fundamental_as_of` and
`BarStepContext.fundamental` return only records satisfying `known_at_ns <= bar.close_ns`,
eliminating restatement and earnings-release lookahead bias by construction:

| Column | Type | Meaning |
| --- | --- | --- |
| `symbol` | ASCII (`<= 15` bytes) | Instrument symbol |
| `period_end_ns` | `u64` | Accounting period end date in Unix nanoseconds |
| `known_at_ns` | `u64` | Public filing availability timestamp (`SEC` Form 10-Q / 10-K acceptance time) |
| `metric` | string | Metric key (`eps`, `roe`, `book_to_market`, `carry_bps`) |
| `value` | finite `f64` | Reported point-in-time value |

---

## Post-trade execution fills CSV (`Tca.from_fills_csv`)

| Column | Type | Meaning |
| --- | --- | --- |
| `fill_ns` | `u64` | Execution timestamp in Unix nanoseconds |
| `venue` | string | Executing venue identifier (`IEX_DARK`, `EDGX_INV`, `NASDAQ`, `BATS_LIT`) |
| `symbol` | ASCII (`<= 15` bytes) | Executed symbol |
| `side` | `Buy` · `Sell` | Parent/child order direction |
| `qty` | decimal `> 0` | Executed shares or lots |
| `fill_price` | decimal `> 0` | Child fill execution price |
| `mid_at_fill` | decimal `> 0` | Consolidated NBBO / reference midprice at `fill_ns` (effective spread reference) |
| `mid_plus_1s` | decimal `> 0` | Consolidated midprice `+1s` post-fill (realized spread & adverse-selection markout) |
| `fee_cash` | finite `f64` | Explicit venue fee (`> 0`) or maker rebate (`< 0`, negative reduces shortfall) |

---

## Binary formats (`DBN` and Apache Parquet)

- **Databento `DBN` (`Feed.from_dbn_bytes`, `Feed.from_framed_dbn`):** Decodes raw 48-byte `MBO`
  buffers as well as framed `DBN` streams across `MBO`, `MBP-1`, `MBP-10`, `Trades`, and `OHLCV-1m`
  schemas using fixed-point `1e-9` prices (`tick_1e9 = 10_000_000` for `$0.01` ticks).
- **Apache Parquet (`Feed.from_parquet_bytes`, `stratyx::data::read_book_events_parquet_bytes`):**
  Zero-copy columnar ingestion and export of normalized `BookEvent` streams and `FillRecordRow` TCA
  blotters (enabled by default in native Rust and Python builds via `feature = "parquet"`).
