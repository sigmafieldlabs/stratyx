# Stratyx documentation

This folder contains Stratyx's task-by-task guides, runnable multi-language examples, mathematical
methods sheets, data specifications, performance benchmarks, and generated API references across
Python, JavaScript/TypeScript (WebAssembly), and Rust.

## Reading paths

### Learn by doing

Start with the [Library guides and Microstructure & Algorithmic Trading Workbook](guides/README.md)
— an 11-group, 46-chapter progressive workbook covering Level-3 Market-By-Order books, 9-clock bar
resampling, Point-in-Time (`PIT`) universes, electronic market making (Avellaneda–Stoikov, `GLFT`,
`SVI` / American options, `Uniswap v3` & `LVR`), optimal execution (`TWAP`, `VWAP`, `POV`,
Almgren–Chriss, Obizhaeva–Wang, coupled cross-impact baskets), Perold `TCA` & `MiFID II` venue
scorecards, microstructure signals (`OFI`, `VPIN`), econometrics & purged walk-forward ML,
overfitting-aware tournaments (`PSR`, `DSR`, `CSCV / PBO`), WebWorkers, and zero-allocation Rust
live OEMS / `FIX 4.2/4.4` gateways.

### Check a model or convention

Start with [Methods and validation](methods/README.md) for exact equations, fixed-point tick/lot
rules, sign conventions, and tolerances:

- [Order books and queue physics](methods/order-books-and-queues.md)
- [Bar clocks and point-in-time data](methods/bars-and-pit-data.md)
- [Optimal execution and impact](methods/execution-and-impact.md)
- [Electronic market making](methods/market-making.md)
- [Options smiles and DeFi AMMs](methods/options-and-defi-amms.md)
- [Signals, econometrics and ML](methods/signals-econometrics-and-ml.md)
- [Backtests and overfitting controls](methods/backtests-and-overfitting.md)
- [TCA and venue scorecards](methods/tca-and-markouts.md)
- [Risk, OEMS, wire protocols and reports](methods/risk-oems-and-reports.md)

### Data, APIs and performance

- [Data guide](data.md): bundled zero-I/O cross-asset datasets and CSV / `Databento DBN` / Apache
  Parquet schemas.
- [Python API reference](reference/python.md) and
  [JavaScript & TypeScript API reference](reference/javascript.md): auto-generated from the shipped
  packages via `scripts/reference_docs.py`.
- [Performance](performance.md): single-digit nanosecond wire/book microbenchmarks, `205 ns`
  in-memory tick-to-trade latency, and zero-allocation architecture.

### Architecture and engineering specifications

1. [00 — Vision and Scope](00-vision-scope.md): target desks, strategy spectrum, asset classes,
   language surfaces, and desk-readiness criteria.
2. [01 — Architecture](01-architecture.md): two-tier public surface, multi-speed simulation design,
   fixed-point microstructure conventions, and decoupled `Finalytics` / `TenorQuant` trait bridges.
3. [02 — Module Map](02-module-map.md): crate-by-crate responsibility catalog across the workspace.
4. [03 — Testing and Verification](03-testing.md): zero-allocation `GlobalAlloc` CI gates,
   queue-depletion & accounting invariants, property testing, and cross-language parity.
5. [04 — Roadmap](04-roadmap.md): phased implementation milestones and quantitative exit gates.
6. [05 — References](05-references.md): foundational market microstructure, optimal execution,
   market making, econometrics, machine learning, and regulatory literature.

## Source-of-truth rules

| Concern | Source of truth |
| --- | --- |
| Task-by-task guides & verified 3-language examples | `guides/` and `examples/` (`python3 scripts/guides.py`) |
| Exact public signatures and docstrings | Rustdoc and generated references (`reference/python.md`, `reference/javascript.md`) |
| Mathematical equations and sign conventions | `methods/` |
| Machine-readable configuration schemas | `../schema/` (`cargo run -p stratyx-codegen -- --check`) |
| Measured latency and throughput | `performance.md` (`cargo bench`) |
