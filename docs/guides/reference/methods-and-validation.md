---
description: Read every microstructure model, stochastic control solver, sign convention and numerical verification sheet behind Stratyx.
---

# Check the methods and validation

The methods sheets define the exact equations, fixed-point tick conventions, timing rules, and analytical identities that Stratyx computes. Consult them whenever you want to verify a boundary condition, sign rule, or estimator formula behind a blotter or tearsheet metric.

## Microstructure, order books and data clocks

| Method sheet | What it defines |
| --- | --- |
| [Order books and queue physics](../../methods/order-books-and-queues.md) | `L3SlabBook` `Price-Time FIFO` and `CME Pro-Rata + Top` matching, Stoikov microprice, `Post-Only` / `Iceberg` / `STP`, asymmetric wire latency queues, and passive queue-depletion models |
| [Bar clocks and point-in-time data](../../methods/bars-and-pit-data.md) | `Time`, activity (`Tick`, `Volume`, `Dollar`), signed-imbalance, and run bar clocks; strict `known_at_ns <= ts_ns` Point-in-Time fundamental causality |

## Optimal execution, market making and derivatives

| Method sheet | What it defines |
| --- | --- |
| [Optimal execution and impact](../../methods/execution-and-impact.md) | `TWAP`, U-shape `VWAP`, `Bounded POV`, Almgren–Chriss hyperbolic trajectories with alpha drift, Obizhaeva–Wang transient book resilience, and coupled cross-impact matrix basket execution |
| [Electronic market making](../../methods/market-making.md) | Avellaneda–Stoikov reservation price and optimal spread, quote-flicker hysteresis, and infinite-horizon bounded-inventory `GLFT` quoting |
| [Options smiles and DeFi AMMs](../../methods/options-and-defi-amms.md) | Gatheral raw-`SVI` arbitrage-checked implied-volatility calibration, Black-76 Greeks, Barone–Adesi–Whaley American early exercise, Whalley–Wilmott delta bands, `Uniswap v3` concentrated liquidity, and pathwise `LVR` |

## Econometrics, validation, TCA and live OEMS

| Method sheet | What it defines |
| --- | --- |
| [Signals, econometrics and ML](../../methods/signals-econometrics-and-ml.md) | Multi-level `OFI`, `VPIN`, Kyle's $\lambda$, Roll spread, Johansen VECM cointegration, online Kalman dynamic hedge ratios, $O(N)$ Ozaki Hawkes MLE, fractional differentiation, and purged walk-forward ML |
| [Backtests and overfitting controls](../../methods/backtests-and-overfitting.md) | Causal vector and `MFT` accounting, linear + square-root market impact, Probabilistic Sharpe (`PSR`), Bailey–López de Prado Deflated Sharpe (`DSR`), `CSCV / PBO`, and Walk-Forward retention |
| [TCA and venue scorecards](../../methods/tca-and-markouts.md) | Perold 4-component Implementation Shortfall identity, benchmark slippage signs, post-fill adverse-selection markouts, and `MiFID II` venue scorecards |
| [Risk, OEMS, wire protocols and reports](../../methods/risk-oems-and-reports.md) | Historical and Cornish–Fisher `VaR`/`CVaR`, `SEC Rule 15c3-5` 5-stage pre-trade risk firewall, `FIX 4.2/4.4` / `ITCH 5.0` / `CME SBE` / `STRX` wire framing, and 6-tearsheet metric definitions |

## Shared conventions, schemas and benchmarks

- [Methods and validation conventions](../../methods/README.md) specifies the fixed-point tick (`PriceTicks(i64)`), lot (`LotQty(i64)`), tenths-of-basis-point (`Bps(i32)`), sign, annualization, and all-at-once `ValidationReport` conventions shared across all crates.
- [Data guide](../../data.md) documents the CSV, DataFrame, `Databento DBN`, and Apache Parquet column schemas alongside the nine compiled-in zero-I/O datasets.
- [Performance](../../performance.md) reports Criterion latency distributions (`205 ns` median in-memory tick-to-trade, `0` hot-path heap allocations), WebAssembly bundle budgets, and algorithmic complexity bounds.
