# Architecture

**Stratyx** is organized as a **15-crate Cargo workspace** (plus Python `PyO3` ABI3 bindings, WebAssembly/Worker bindings, schema codegen, zero-allocation audit, and parser fuzz-check suites) separating a **100% WebAssembly-compatible computational, wire-codec, and practitioner-API core** (`12` crates) from **native live runtime and public BYOK venue adapters** (`2` crates), unified behind the **`stratyx` facade**.

## 1. Two-Tier Public API Surface

Matching `Finalytics` and `TenorQuant`, Stratyx presents two complementary entry layers:

- **Tier 1 — Practitioner Front Door (`stratyx-api`, re-exported at `stratyx::*` and `stratyx::prelude::*`):**
  Fluent builders ending in `.build()?` (`Feed`, `Universe`, `StrategySpec`, `OrderMandate`, `ExecMethod`, `RiskPolicy`, `Tca`), compiled-in zero-I/O `datasets`, multi-issue `ValidationReport` (`ValidationError.issues` in Python and TypeScript), and uniform `.results` + `Report` (`Display` 80-column desk blotter + `.to_html()` / `.show()` self-contained light/dark inline-SVG HTML5 tearsheet).
- **Tier 2 — Engine Building Blocks (`stratyx::{core, book, wire, data, signals, oms, execution, strategy, sim, analytics, reports, live, adapters}`):**
  Direct zero-allocation access to `L3SlabBook`, `ContingentOrderBook`, `MatchingEngine`, `FixTagCursor`, `ItchMessage`, `SbeGroupCursor`, `DataCatalog`, `PreTradeRiskGate`, `SmartOrderRouter`, `AsQuoteEngine`, `GlftQuoteEngine`, `OptionsChainQuoter`, `ModularStrategyPipeline`, `L3ReplaySimulator`, `MultiVenueSimulator`, `LiveEngineRunner`, and all 8 Tier-1 BYOK venue connectors.

## 2. Native Power Without WASM Compromise

- **Native Rust (`default = ["live", "io", "parallel", "parquet", "onnx"]`) and Python (`stratyx-py`)** enable multi-core `Rayon`, Apache `Arrow`/`Parquet` + `Zstandard` `.dbn.zst`, pure-Rust `tract-onnx`, lock-free `crossbeam` event queues, `HMAC-SHA256` and `secp256k1` `EIP-712`/`EIP-1559` signing, and async `Tokio`/`tokio-tungstenite`/`reqwest` (`rustls`).
- **WebAssembly (`stratyx` with `default-features = false` / `bindings/wasm`)** compiles all 12 core crates cleanly to `wasm32-unknown-unknown` with zero OS, file, socket, or async-runtime dependencies.

## 3. Standalone Completeness + Zero-Copy Trait Ports

Stratyx ships zero Cargo dependencies on `finalytics` or `tenorquant`—providing its own standalone portfolio constructors, Gatheral Raw-`SVI` smile calibration, `Black-76` & American `Barone-Adesi-Whaley` pricers, and `OCC` option expiration/assignment—while exposing `PortfolioTargetSource` and `VolSurfaceSource` trait ports for zero-copy composition inside `sigmafield-core`.

## 4. Three-Tier Public vs. Private Ecosystem Split

1. **Public Tier 1 — Pure-Rust WASM-Safe Core (`stratyx-core` .. `stratyx-api`):**
   Zero OS, file, socket, environment, or async-runtime dependencies. Compiles to `wasm32-unknown-unknown`, `PyPI`, and native `crates.io`.
2. **Public Tier 2 — Native Live Runtime & BYOK Venue Adapters (`stratyx-live`, `stratyx-adapters`):**
   Open-source venue connectivity (`Databento`, `Alpaca`, `Interactive Brokers`, `Binance`, `Deribit`, `Hyperliquid`, `Alloy EVM / Uniswap v3`, institutional `FIX 4.2/4.4`), cryptographic signing, `TokioWsTransport`, `ReqwestRestClient`, `FixSessionState`, `SnapshotDeltaSynchronizer`, `PaperVenueGateway`, and `LiveEngineRunner`.
3. **Private Tier 3 — `SigmaField Trading` Workstation (`SigmaField` monorepo):**
   OS Keychain (`keyring`) & AES-256-GCM cloud credential vault, broker OAuth2 proxies, 24/7 managed live nodes, licensed survivorship-bias-free PIT data lake (`sigmafield-data`), Bloomberg/LSEG/Prime-Brokerage bridges, SHA-256 `EvidenceManifest` regulatory audit packs, zero-copy `Finalytics × TenorQuant × Stratyx` in-memory composition (`sigmafield-core`), and the Web + `app.sigmafield.trading` Tauri v2 Desktop OEMS cockpit.
