# Changelog

All notable changes to **Stratyx** will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.1.0] - 2026-12-24

### Added

- **14-Crate Deterministic Rust Engine & Multi-Language Bindings:** Initial public release of the
  Stratyx workspace (`stratyx-core`, `stratyx-book`, `stratyx-data`, `stratyx-execution`,
  `stratyx-oms`, `stratyx-signals`, `stratyx-wire`, `stratyx-analytics`, `stratyx-live`,
  `stratyx-strategy`, `stratyx-reports`, `stratyx-sim`, `stratyx-api`, and `stratyx`) with zero
  `unsafe` code, panic-free fixed-point arithmetic (`PriceTicks`, `LotQty`), Python bindings
  (`PyO3` `abi3-py310`, zero required runtime dependencies, PEP 3118 / NumPy / pandas / Polars /
  PyArrow bridges, and PEP 783 Pyodide support), and WebAssembly bindings (`wasm-bindgen` ESM,
  Node.js, and dedicated `EngineClient` Web Worker transport).
- **L3 Market Microstructure, Matching & Market Making:** Pre-allocated zero-allocation
  `L3SlabBook` and `L2Book`, deterministic FIFO queue-depletion simulator (`Feed::replay` and
  custom callback/trait strategies), configurable exchange/wire latency profiles with cancel-race
  telemetry, `PostOnly` / `PostOnlySlide` / `Iceberg` / `Bracket` order mechanics,
  Avellaneda-Stoikov and Guéant-Lehalle-Fernandez-Tapia (`GLFT`) optimal quoting with quote
  hysteresis, Stoikov microprice / `OFI` / `VPIN` adverse-selection skewing, `SVI` volatility-smile
  calibration, Barone-Adesi-Whaley (`BAW`) American option valuation, and Uniswap v3
  concentrated-liquidity AMM Loss-Versus-Rebalancing (`LVR`) simulation.
- **Agency Execution, Smart Order Routing & Post-Trade TCA:** Benchmark and optimal execution
  solvers (`TWAP`, `VWAP`, `POV`, single-asset Almgren-Chriss, coupled multi-asset cross-impact
  matrix Almgren-Chriss `OrderMandate::solve_basket`, and Obizhaeva-Wang transient book
  resilience), lit/dark multi-venue Smart Order Routing (`SOR`), Perold Implementation Shortfall
  decomposition (`Tca`), multi-horizon post-fill markout curves, and toxic-sweep venue scorecards.
- **Multi-Asset Alpha, Econometrics, Microstructure ML & Overfitting Audits:** Zero-lookahead
  causal `Universe` backtesting with Point-in-Time (`PIT`) fundamental alignment, Johansen `VECM`
  eigenvalue cointegration, online Kalman filter dynamic hedge ratios, Hawkes self-exciting arrival
  MLE, memory-preserving fractional differentiation, triple-barrier labeling with purged and
  embargoed walk-forward validation, zero-allocation linear/GBDT and optional `ONNX` model
  inference, 16 canonical cross-asset strategy templates, Bailey–López de Prado Probabilistic and
  Deflated Sharpe Ratios (`PSR` / `DSR`), and `CSCV` Probability of Backtest Overfitting (`PBO`).
- **Unified `StrategyScript` API, Live OEMS & Self-Contained Tearsheets:** Vendor-neutral unified
  `Strategy` + `Runner` scripting surface across Rust, Python, and JavaScript/TypeScript with
  coarse/fine universe screening, risk-parity/HRP/mean-variance sizing, realistic cross-margin and
  queue-depletion execution models, and character-for-character identical 80-column desk blotters
  and light/dark inline-SVG HTML5 tearsheets; vendor-neutral `WireTransport`, zero-copy FIX 4.2/4.4,
  SBE, ITCH 5.0, and OUCH codecs, deterministic event journaling, and sub-microsecond
  `PreTradeRiskGate` in `stratyx-live`; 7 compiled-in cross-asset datasets.
- **Multi-Language Guides, Methods Sheets & Verified API References:** 46 guide chapters across 11
  topic groups with 86 runnable Python, JavaScript, and Rust example suites verified in CI via
  `scripts/guides.py`, 9 mathematical methods & validation references in `docs/methods/`, JSON
  Schemas in `schema/`, and drift-checked Python and JavaScript/TypeScript API reference manuals in
  `docs/reference/`.

[Unreleased]: https://github.com/sigmafieldlabs/stratyx/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/sigmafieldlabs/stratyx/releases/tag/v0.1.0
