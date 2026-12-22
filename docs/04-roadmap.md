# Roadmap (`P0` – `P9` & Institutional Hardening `U1` – `U8`)

**Stratyx** was built in strict dependency order (`P0`–`P9`) and expanded through the 8-wave Institutional Hardening & Full-Parity Upgrade (`U1`–`U8`). Every wave concludes with numerical, allocation, lint, rustdoc, Python `pytest`, and WebAssembly `node --test` verification gates.

## Foundation Phases (`P0` – `P9`)

| Phase | Theme | Primary Crates | Status |
|---|---|---|:---:|
| **P0** | **Workspace Skeleton & Core Contracts** | Workspace root + initial contracts | **Complete** |
| **P1** | **Zero-Allocation Order Books, Matching & Wire Codecs** | `stratyx-core`, `stratyx-book`, `stratyx-wire`, `tools/alloc-audit` | **Complete** |
| **P2** | **Nanosecond Queue/Latency Simulator & Columnar Backtester** | `stratyx-data`, `stratyx-sim` | **Complete** |
| **P3** | **Deterministic OMS, Multi-Asset Ledger & SEC 15c3-5 Firewall** | `stratyx-oms` | **Complete** |
| **P4** | **Signals, Econometrics & Pure-Rust Zero-GIL Machine Learning** | `stratyx-signals` | **Complete** |
| **P5** | **Agency Optimal Execution & Multi-Venue Smart Order Routing** | `stratyx-execution` | **Complete** |
| **P6** | **Market Making, Multi-Leg Options MM & Crypto/DeFi Strategies** | `stratyx-strategy` | **Complete** |
| **P7** | **Institutional TCA, Markout Wheels, Alpha Rigor & HTML5 Tearsheets** | `stratyx-analytics`, `stratyx-reports` | **Complete** |
| **P8** | **Live Engine, `PaperVenue` & 8 Tier-1 Public BYOK Venue Adapters** | `stratyx-live`, `stratyx-adapters` | **Complete** |
| **P9** | **Practitioner Front Door (`stratyx-api`), Codegen, PyO3/WASM & Fuzzing** | `stratyx-api`, `stratyx`, `tools/codegen`, `bindings/python`, `bindings/wasm`, `tools/fuzz-checks` | **Complete** |

## Institutional Hardening & Full-Parity Upgrade (`U1` – `U8`)

| Wave | Scope | Status |
|---|---|:---:|
| **U1** | Rule-backed Exchange Session Calendars (`NYSE`/`CME`/`Eurex`/`LSE`/`FX`/`Crypto`), `LULD` Bands, `Reg SHO` SSR, `ContingentOrderBook` (`Stop`/`StopLimit`/`Trailing`/`MIT`/`LIT`/`GTD`), `Post-Only` 1-tick Slide | **Complete** |
| **U2** | Multi-currency `CashBook`, `Reg-T` / 16-scenario `SPAN` / tiered perp margin, `OCC` option expiry & assignment, `OTO`/`OCO`/`Bracket` OMS, 5-stage `ModularStrategyPipeline`, Gatheral `SVI` & American `BAW`, reactive `MultiVenueSimulator`, `Rayon` Walk-Forward Validation | **Complete** |
| **U3** | Framed `Databento DBN v2` (`.dbn`/`.dbn.zst` across `Mbo`/`Mbp1`/`Mbp10`/`Trades`/`Ohlcv`), Apache `Arrow`/`Parquet` IO, partitioned `DataCatalog` with lazy $O(\log K)$ causal `k`-way merger | **Complete** |
| **U4** | `Johansen` ($N \ge 2$) VECM cointegration, Ozaki $O(N)$ `Hawkes` MLE, `tract-onnx` `OnnxModel`, coupled Multi-Asset Cross-Impact Matrix `Almgren–Chriss`, `PortfolioRiskMetrics` & Underwater Drawdown SVG tearsheets | **Complete** |
| **U5** | Expanded `stratyx-api` workflows (`WalkForwardRun`, `BasketExecutionRun`, `Feed::replay_reactive`, DBN/Parquet loaders) & 6 runnable Rust examples (`crates/stratyx/examples/*.rs`) | **Complete** |
| **U6** | Lock-free `crossbeam` `SpscEventBus`, `TradingState` (`Enabled`/`ReduceOnly`/`Disabled`), `AuditTick` stream, `ExchangeRouter`, `HMAC-SHA256` & `secp256k1` `EIP-712`/`EIP-1559` signing, `TokioWsTransport`, `ReqwestRestClient`, `FixSessionState` machine | **Complete** |
| **U7** | Full Python `PyO3` ABI3 package (`maturin` + `pytest`, PEP 3118/NumPy buffers, DataFrame/Arrow ingestion) & JS/TS WebAssembly package (`build.sh`, sync Node, async Browser, `[Symbol.dispose]`, dual Browser/Node `StratyxWorkerClient`, `node --test`) | **Complete** |
| **U8** | `proptest` conservation suites, Criterion `benches/`, `300+` workspace + language tests, and 3 flagship `README.md`s (`Rust`, `Python`, `JavaScript/TypeScript`) | **Complete** |

## Next Integration & `v0.1.0` Release Gate

1. **SigmaField Trading Workstation Integration Test:** Wire `stratyx` alongside `finalytics` and `tenorquant` inside `sigmafield-core` and exercise end-to-end OEMS, L3 replay, TCA, and paper/live connector workflows.
2. **Multi-Language Workbook Guides (`docs/guides/`):** Author synchronized 3-language (Rust, Python, TypeScript/WASM) practitioner guides after workstation stress-testing concludes.
3. **`v0.1.0` Registry Publish:** Tag and publish synchronized `0.1.0` artifacts across `crates.io`, `PyPI`, and `npm`.
