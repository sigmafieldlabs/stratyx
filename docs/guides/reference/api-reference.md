---
description: Find the exact Python, JavaScript, TypeScript and Rust interfaces for this Stratyx release.
---

# Find an API definition

The task guides teach Stratyx through complete, runnable microstructure, execution, market-making, and backtesting programs. These API references list every public class, builder, typed dictionary, interface, and function behind them—generated directly from the compiled package sources of this release.

## Python

The Python reference covers the Tier-1 workflow front doors (`Feed`, `Universe`, `Strategy`, `OrderMandate`, `ExecMethod`, `RiskPolicy`, `Tca`, `Runner`, `datasets`), standalone quantitative solvers (`almgren_chriss_schedule`, `fit_johansen`, `fit_hawkes`, `american_option_baw`, `calibrate_svi_smile`, `portfolio_risk_metrics`, `simulate_concentrated_amm`), frozen outcome dataclasses, and the schema-generated `stratyx.types` `TypedDict` definitions.

[Open the Python API reference](../../reference/python.md)

Use it when you know the class or function name and need its exact keyword arguments, default parameters, or outcome fields. Start with `Feed` (single-instrument L3/DBN/Parquet replay and execution frontiers), `Universe` (multi-asset OHLCV + Point-in-Time factor backtests, `DSR`/`CSCV` tournaments, and walk-forward validation), `Tca` (post-trade Perold Implementation Shortfall and venue scorecards), or `Runner` (unified `Strategy` scripts).

## JavaScript and TypeScript

The JavaScript and TypeScript reference is generated directly from the npm WebAssembly package's `.d.ts` declarations (`index.d.ts`, `client.d.ts`, and `types.d.ts`). It documents all main-thread classes, `Float64Array` zero-copy buffer accessors, `[Symbol.dispose]` / `.free()` lifecycle methods, `StratyxWorkerClient` (`stratyx/client.js`), and `"type"`-tagged TypeScript union interfaces (`stratyx/types`).

[Open the JavaScript and TypeScript API reference](../../reference/javascript.md)

Because the npm package ships these exact `.d.ts` declarations alongside `stratyx_bg.wasm`, TypeScript editors and bundlers verify the same signatures at compile time without separate `@types` packages.

## Rust

Rust's crate documentation covers both the Tier-1 practitioner facade (`stratyx` crate root and `stratyx::prelude::*`) and the Tier-2 zero-allocation engine submodules (`book`, `wire`, `data`, `signals`, `oms`, `execution`, `strategy`, `sim`, `analytics`, `reports`, and `live`), including Cargo feature flags and trait contracts (`EngineStrategy`, `MarketDataFeed`, `ExecutionGateway`, `WireTransport`, `PortfolioTargetSource`, `VolSurfaceSource`).

[Open the Rust API reference on docs.rs](https://docs.rs/stratyx)

The Rust systems chapters in these guides demonstrate complete Tier-2 and live OEMS programs; `docs.rs` provides every struct field, enum variant, and error invariant across the workspace.

## Zero-drift reference verification

`python3 scripts/reference_docs.py` introspects the installed `stratyx` Python package AST/docstrings and the WebAssembly package's TypeScript declarations to regenerate both hosted reference files. `python3 scripts/guides.py` runs that check on every CI pass and fails immediately if committed documentation drifts from the compiled Python, TypeScript, or JSON Schema surface.
