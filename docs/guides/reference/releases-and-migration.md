---
description: Review Stratyx 0.1.0 release notes, Cargo feature flags, bundled zero-I/O dataset provenance, WebAssembly bundle budgets and semantic versioning guarantees.
numbers: [0.1, 2.5, 3.10, 1.88]
---

# Releases, feature flags and stability

This page summarizes the release history, compile-time Cargo feature matrix, deterministic dataset provenance, and binary/API stability guarantees for `Stratyx 0.1.0`.

## Changelog and architecture

The repository changelog tracks added models, wire codecs, schema updates, and fixes across every release.

[Open the full changelog](../../CHANGELOG.md)

For the workspace dependency DAG and two-tier public API boundary separating WASM-pure analytical crates from optional native filesystem and network transports, see [Architecture](../../01-architecture.md), [Data guide](../../data.md), and [Performance](../../performance.md).

## Bundled zero-I/O datasets

Stratyx compiles nine deterministic, fixed-seed datasets directly into both the native Rust/Python binaries and the WebAssembly module. No guide, unit test, or benchmark performs hidden network downloads:

| Dataset (`datasets.*`) | Domain & Asset Class | Provenance & Role |
| --- | --- | --- |
| `l3_equity_feed` (`aapl_l3.csv`) | `AAPL` intraday Level-3 `MBO` (`608` events) | Deterministic seeded limit-order-book stream for FIFO queue, latency, and maker-rebate testing |
| `l3_crypto_perp_feed` | `BTCUSDT` 24/7 perpetual futures Level-3 `MBO` | Seeded continuous perp order-book stream for `GLFT` and funding/inventory skew tests |
| `l3_fx_spot_feed` | `EURUSD` institutional FX ECN Level-3 `MBO` | Seeded sub-pip ECN book stream for high-turnover quote-flicker and latency analysis |
| `multi_asset_universe` (`multi_asset_bars.csv` + `pit_fundamentals.csv`) | `AAPL`, `AMZN`, `JPM`, `MSFT`, `NVDA` + `SPY` benchmark (`1,043` daily periods) | Seeded multi-year daily OHLCV series paired with filing-lagged (`known_at_ns`) quarterly `PIT` disclosures |
| `multi_asset_macro_futures_universe` | `ES`, `ZN`, `E6`, `GC`, `CL` daily futures | Seeded multi-product CTA trend and carry universe across equities, rates, FX, metals, and energy |
| `rates_credit_rv_universe` | `UST2Y`, `UST10Y`, `SOFR10Y`, `CDXIG`, `IGCORP` | Seeded sovereign curve, swap-spread, and CDS-bond basis relative-value universe |
| `eth_usdc_amm_pool` / `simulate_concentrated_amm` | `ETH/USDC` concentrated-liquidity `Uniswap v3` pool | Deterministic tick-liquidity fixture for concentrated LP fee vs. `LVR` and perp delta-hedge audits |
| `execution_mandate` | `50,000`-share `AAPL` parent buy mandate | Canonical `10`-slice institutional parent order for `TWAP` / `VWAP` / `POV` / `AC` / `OW` frontiers |
| `sample_fills_tca` (`multi_venue_fills.csv`) | Multi-venue child fills (`IEX_DARK`, `EDGX_INV`, `NASDAQ`, `BATS_LIT`) | Seeded dark, inverted, and lit fill blotter with `+1s` midprice markouts for Perold `IS` and `MiFID II` TCA |

All bundled datasets are synthetic fixtures engineered to exercise realistic microstructure edge cases (queue depletion, `CancelReject` wire races, filing-lagged `PIT` fundamentals, and multi-venue dark/inverted routing); they are never investment recommendations.

## Cargo feature flags and WebAssembly budget

With `default-features = false`, the entire `stratyx` facade compiles cleanly to `wasm32-unknown-unknown` with zero OS, filesystem, socket, or async-runtime dependencies, shipping under a hard `2.5` MiB gzipped WebAssembly bundle budget enforced in CI.

| Cargo feature | Enabled by default | What it activates |
| --- | --- | --- |
| `live` | Yes | `stratyx::live` (`LiveEngineRunner`, `LiveStrategySession`, `FixExecutionAdapter`, `PaperVenueGateway`, and `TokioWsTransport` / `ReqwestRestClient` via `stratyx-live/net`) |
| `io` | Yes | `stratyx::io` native filesystem helpers (`read_l3_feed`, `read_universe_bars`, `read_fills_tca`, `write_html`) |
| `parallel` | Yes | Multi-core `rayon` parallelization across multi-candidate tournaments and walk-forward folds |
| `parquet` | Yes | Columnar Apache Parquet `BookEvent` and TCA fill-blotter readers/writers plus `.dbn.zst` Zstandard decompression |
| `onnx` | Yes | Pure-Rust `tract-onnx` inference inside `stratyx::signals` |
| `schema` | No | `schemars::JsonSchema` derives across all public configuration and result structs for `schema/*.schema.json` codegen |

## Supported toolchains and `0.1` stability guarantees

- **Minimum supported toolchains:** Rust `1.88`+ (`edition = "2024"`, `#![forbid(unsafe_code)]` across every crate), Python `3.10`+ (`PyO3` `abi3` wheels with zero required runtime dependencies), and ES2022+ JavaScript runtimes (modern browsers and Node.js with WebAssembly + Web Workers / `worker_threads`).
- **Semantic versioning (`0.1.x`):** Patch releases (`0.1.x`) preserve strict backward compatibility across Python keyword signatures, TypeScript `.d.ts` interfaces, `"type"`-tagged `StrategySpec` / `ExecMethod` JSON schemas, and `STRX` version-`1` binary journal frame headers. Breaking changes during the `0.x` series increment the minor version (`0.2.0`) and carry explicit migration notes in `CHANGELOG.md`.
