# Vision and Scope

**Stratyx** is an institutional-grade Rust library for algorithmic trading, market microstructure modeling, optimal agency execution, market making, quantitative alpha research, transaction cost analysis (TCA), and live multi-venue order routing across global asset classes.

## Target Users and Capabilities

| User / Desk | Required Capability |
|---|---|
| **Low- & Medium-Frequency Systematic Quants** | Point-in-time (PIT) fundamentals, corporate-action & continuous-futures handling, cross-sectional factor neutralization, fast columnar sweeps, IC/RankIC decay, PSR/DSR/PBO overfitting defense, and capacity estimation. |
| **Agency Execution Desks & Broker-Dealers** | TWAP, seasonality VWAP, bounded POV, Almgren–Chriss ($\sinh/\cosh$ + alpha tilt), Obizhaeva–Wang transient-impact trajectories, tactical queue pegging, multi-venue Lit/Inverted/Dark SOR, and Perold 4-part TCA + venue scorecards. |
| **Electronic & High-Frequency Market Makers** | Zero-allocation $O(1)$ L2/L3 order books, ITCH/SBE/FIX framing, nanosecond queue-position & asymmetric-latency simulation, Avellaneda–Stoikov / GLFT inventory-skew quoting, OTR budgets, VPIN/Hawkes/OFI toxicity guards, and multi-horizon markout wheels. |
| **Listed & OTC Options Market Makers** | Strike-expiry option chain auto-quoting off pluggable volatility surfaces, portfolio $\Delta/\Gamma/\mathcal{V}/\Theta$ inventory skew, multi-leg combo execution, pin/assignment guards, mass-quote protection, and Whalley–Wilmott delta-hedging bands. |
| **Crypto CeFi & DeFi Quantitative Desks** | Linear/inverse perpetual funding skew & cash-and-carry basis strategies, concentrated-liquidity AMM (`Uniswap v3/v4`) range management, analytical & realized Loss-Versus-Rebalancing (`LVR`), and CEX-DEX cross-venue hedging. |
| **ML & RL Microstructure Researchers** | Standardized zero-skew rolling microstructure `FeaturePipeline`, embedded pure-Rust ONNX (`tract`) and native GBDT inference in Rust/WASM without a Python GIL, and action-shielded RL execution/quoting wrappers. |
| **Risk, Compliance & Operations** | Deterministic OMS lifecycle, sub-30ns SEC Rule 15c3-5 / MiFID II RTS 6 pre-trade firewall, worst-case pending+filled exposure accounting, atomic kill switches, Self-Trade Prevention (`STP`), and bit-identical binary event journals. |

## Language Surfaces

- **Rust (`stratyx` on `crates.io`):** Primary typed API, monomorphized zero-overhead traits, and semantic-versioning boundary.
- **Python (`stratyx` on `PyPI`):** Thin `PyO3` ABI3 bindings with zero-copy numeric/Arrow buffer handoff for research sweeps, ML model export, and notebook tearsheets (`_repr_html_`).
- **WebAssembly / TypeScript (`stratyx` on `npm`):** Thin `wasm-bindgen` package exposing the entire computational core (L3 book replay, options/AMM market makers, execution algos, TCA & DSR tearsheets) to browser Web Workers and Node.js.
- **Workstation Applications (`SigmaField Trading`):** Separate private repository consuming `stratyx`, `finalytics`, and `tenorquant` together in native Rust (`sigmafield-core`) and Tauri v2 Desktop (`app.sigmafield.trading`).

## Non-Goals of the Public Library

- Stratyx does **not** custody user credentials, host OAuth2 client secrets, or operate multi-tenant cloud runners (handled privately by `SigmaField Trading`).
- Stratyx does **not** redistribute proprietary or scraped market data; callers supply their own feeds/files (BYOK) or connect to licensed feeds inside `SigmaField`.
- Stratyx does **not** couple to any graphical UI framework or hard-depend on `Finalytics` or `TenorQuant` crates (interoperating cleanly via traits and shared JSON/Decimal conventions).

## Desk-Readiness Criteria

| Area | Criterion |
|---|---|
| **Hot-Path Allocations** | `0` heap allocations per tick-to-trade cycle across L3 book mutation, wire framing, pre-trade risk gate, and built-in quoting kernels (verified via custom `GlobalAlloc` CI harness). |
| **Accounting Conservation** | Cash + realized PnL + unrealized MTM + fees/rebates + funding/borrow accruals reconcile to `< 1e-12` (and exact fixed-point ticks/Decimal lots) across arbitrary partial-fill/cancel-reject sequences. |
| **Trajectory & Model Identities** | Almgren–Chriss approaches exact TWAP as $\lambda \to 0$; Perold 4-part IS components telescope identically to total paper-vs-realized shortfall; AMM virtual reserves satisfy constant-liquidity tick invariants to `< 1e-12`. |
| **Determinism** | Identical event stream + latency seed produces bit-identical fills, event journals, TCA metrics, and HTML5/ASCII tearsheets across single-threaded WASM and multi-threaded native Rayon sweeps. |
| **Safety & Hygiene** | `unsafe_code = "forbid"`, zero `unwrap`/`expect`/`panic!`/`todo!` across all workspace targets, and 100% public rustdoc coverage. |
