# Architecture

This document is a concise map of the **Stratyx** codebase for contributors.

## Principles

1. **Two-Tier Public Surface (Ergonomic Front Door + Deep Engine Primitives).** `stratyx-api` (re-exported at the `stratyx` root and `stratyx::prelude::*`) gives researchers, students, and application engineers a uniform fluent builder surface (`Feed`, `Universe`, `StrategySpec`, `OrderMandate`, `ExecMethod`, `RiskPolicy`, `Tca`, `Report`, `Show`, `datasets`), while `stratyx::{core, book, wire, data, signals, oms, execution, strategy, sim, analytics, reports, live, adapters}` exposes every low-latency engine primitive without abstraction tax.
2. **Native multi-core & I/O power without compromising WebAssembly.** Native Rust (`stratyx` default features = `["live", "io", "parallel", "parquet", "onnx"]`) and Python (`stratyx-py`) enable multi-core `Rayon`, Apache `Arrow`/`Parquet` + `Zstandard` `.dbn.zst`, pure-Rust `tract-onnx`, lock-free `crossbeam` queues, `HMAC-SHA256` + `secp256k1` `EIP-712`/`EIP-1559` signing, and async `Tokio`/`tokio-tungstenite`/`reqwest` (`rustls`). Simultaneously, all twelve core computational crates (`stratyx-core` through `stratyx-api`) and `stratyx` with `default-features = false` compile cleanly to `wasm32-unknown-unknown` with zero OS, file, socket, or async-runtime dependencies.
3. **Standalone completeness + zero-copy trait composition.** Stratyx ships zero Cargo dependencies on `finalytics` or `tenorquant`—including its own standalone portfolio constructors, Gatheral Raw-`SVI` smile calibrator, `Black-76` & American `Barone-Adesi-Whaley` pricers, and `OCC` option expiration/assignment—while exposing `PortfolioTargetSource` and `VolSurfaceSource` trait ports for zero-copy composition inside multi-library workstations.
4. **Public BYOK connectivity, cleanly isolated.** Live session supervision (`stratyx-live`) and open-source exchange/brokerage/data connectors (`stratyx-adapters`) live behind the `live` feature on `stratyx`. Callers supply endpoint configurations, signers, and `WireTransport` streams explicitly; Stratyx never embeds hardcoded secrets, never accesses undocumented keystores, and never scrapes web pages.
5. **Exact where ticks, lots, and money are counted.** Order-book prices and quantities use 64-bit integer fixed-point ticks (`PriceTicks`) and lots (`LotQty`) parameterized by `TickScale` and dynamic `TickLadder` rules, with exact `rust_decimal::Decimal` converters and multi-currency `CashBook` accounting.
6. **Zero `unsafe` and certified zero hot-path allocations.** `unsafe_code = "forbid"` applies across all 15 library crates and bindings (only the unpublished `tools/alloc-audit` test harness implements `GlobalAlloc` to certify `0` steady-state heap allocations across L3/L2 books, FIFO/Pro-Rata matching, wire codecs, risk gates, and quoters).
7. **Backtest = Paper = Live.** Strategies, pre-trade risk firewalls, and binary `STRX` journals compose identically across `L3ReplaySimulator`, `MultiVenueSimulator`, `PaperVenueGateway`, and `LiveEngineRunner`.
8. **Thin bindings and single-source schemas.** Rust types with `schemars` (`tools/codegen`) generate `schema/*.schema.json`, from which `scripts/generate_types.py` derives `bindings/python/python/stratyx/_types.py` and `bindings/wasm/types.d.ts`.

## Crates & Tooling DAG

```text
stratyx-core        errors, multi-issue ValidationReport, packed SymbolId/OrderId, fixed-point ticks/lots,
                    clocks, ExchangeCalendar (NYSE/CME/Eurex/LSE/FX/Crypto), LULD bands, Reg SHO SSR
   ↑
stratyx-book        65,536-tick bitmap & intrusive OrderSlab L3 book, L2PriceBook, ConsolidatedBook,
                    ContingentOrderBook (Stop/StopLimit/Trailing/MIT/LIT/GTD), PostOnly 1-tick slide,
                    FIFO & CME Pro-Rata+Top matching, Call Auctions, Uniswap v2/v3/v4 AMM & LVR
   ↑         ↑
   |    stratyx-wire       zero-copy MoldUDP64 / ITCH 5.0, CME SBE, stack FIX 4.2/4.4, STRX binary
   |                       event journal, O(1) log-linear HDR latency histograms (WASM-safe)
   |
stratyx-data        9 bar clocks (Time/Tick/Vol/Dollar/Imbalance/Run), PIT fundamentals, corporate actions,
                    continuous futures rolls, framed Databento DBN v2 (.dbn/.dbn.zst), Apache Parquet IO,
                    partitioned DataCatalog with lazy O(log K) causal k-way heap merger
   ↑
stratyx-signals     multi-level OFI, Kyle lambda, Roll spread, Multi-D Hawkes + Ozaki O(N) Hawkes MLE,
                    Hayashi-Yoshida cov, CUSUM, OU MLE, Johansen (N>=2) VECM cointegration, Jacobi PCA,
                    cross-sectional neutralization, GBDT, TCN neural ML, pure-Rust tract-onnx OnnxModel
stratyx-oms         OrderState lifecycle, OTO/OCO/Bracket OmsManager, multi-currency CashBook, FIFO/LIFO/
                    AvgCost + perp funding & Greeks AccountLedger, Reg-T / 16-scenario SPAN / tiered perp
                    margin, OCC option expiry & assignment, SEC 15c3-5 gate, OTR throttle, surveillance
stratyx-execution   Almgren-Chriss (sinh/cosh + alpha tilt), coupled Multi-Asset Cross-Impact Matrix AC,
                    Obizhaeva-Wang, TWAP, U-shape VWAP, Bounded POV, multi-leg spread executor,
                    Cartea-Jaimungal pegger, Dark (MAQ) / Inverted / Lit SmartOrderRouter
   ↑
stratyx-strategy    unified Strategy lifecycle hooks, AS & GLFT quoters + hysteresis, lead-lag MM,
                    Gatheral SVI calibration, Black-76 & American BAW options MM + MMP + Whalley-Wilmott,
                    Perp/Uniswap v3 LP hedger, 5-stage ModularStrategyPipeline, RL shield
stratyx-sim         Rayon-parallel MultiAssetVectorBacktest, closed-loop L3ReplaySimulator, reactive
                    M-venue x K-symbol MultiVenueSimulator, Holdout / Rolling / Anchored Walk-Forward
   ↑
stratyx-analytics   pre-trade impact, Perold 4-part IS TCA, O(1) StreamingMarkoutWheel, MiFID II venue
                    scorecards, A/B power, RankIC decay, Purged K-Fold CV, PSR/DSR/CSCV-PBO,
                    PortfolioRiskMetrics (Sortino/Calmar/Omega/VaR/CVaR/Cornish-Fisher), CPPI
   ↑
stratyx-reports     structured Report model, 80-col ASCII desk blotters, zero-CDN light/dark
                    inline-SVG HTML5 tearsheets (Line, Bar, Waterfall, Underwater Drawdown)
   ↑
stratyx-api         Tier-1 Practitioner Front Door (Feed, Universe, WalkForwardRun, BasketExecutionRun,
                    StrategySpec, OrderMandate, ExecMethod, RiskPolicy, Tca, Show, datasets)
   ↑
stratyx-live        lock-free crossbeam SpscEventBus, LatestSnapshotCell, A/B gap detector,
                    SnapshotDeltaSynchronizer, TradingState (Enabled/ReduceOnly/Disabled), ExchangeRouter,
                    PaperVenueGateway, LiveEngineRunner (COD, reconciliation & AuditTick stream)
   ↑
stratyx-adapters    HMAC-SHA256 & secp256k1 EIP-712/EIP-1559 signing, TokioWsTransport, ReqwestRestClient,
                    FixSessionState machine, and 8 BYOK connectors (Databento, Alpaca, IBKR, Binance,
                    Deribit, Hyperliquid, Alloy EVM / Uniswap v3, FIX 4.2/4.4)
   ↑
stratyx             public Rust facade re-exporting Tier-1 at root/prelude + Tier-2 submodules + io
   ↑
bindings/python     PyO3 0.30 ABI3 extension, GIL-detached workflows, ValidationError.issues, _types.py
bindings/wasm       wasm-bindgen module, sync Node + async Browser + dual Worker & client.js
tools/codegen       emits 10 canonical JSON Schemas under schema/*.schema.json
tools/alloc-audit   GlobalAlloc zero-allocation hot-path certification harness
tools/fuzz-checks   12,000+ adversarial binary/CSV/JSON mutation zero-panic certification suite
```

## Conventions

- All public items are documented (`missing_docs = "deny"`, `RUSTDOCFLAGS="-D warnings"`).
- `unwrap`, `expect`, `panic!`, `todo!`, `unimplemented!`, `dbg!`, `println!`, and `eprintln!` are denied across library and test targets, with zero lint-suppression attributes.
- Input validation accumulates all detected issues into `ValidationReport` rather than aborting on the first field.
