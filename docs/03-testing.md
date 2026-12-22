# Testing and Verification Strategy

Stratyx enforces institutional verification gates across numerical accuracy, accounting conservation, microstructure fidelity, latency/allocation discipline, and cross-language runtime parity.

## 1. Zero-Panic & Zero-`unsafe` Static Gates

- Workspace lints forbid `unsafe` (`unsafe_code = "forbid"`) and deny `unwrap_used`, `expect_used`, `panic`, `todo`, `unimplemented`, `dbg_macro`, `print_stdout`, and `print_stderr` across **library crates, examples, benchmarks, and test suites**, with zero lint-suppression attributes.
- Every public item carries rustdoc (`missing_docs = "deny"`, `RUSTDOCFLAGS="-D warnings"`), documenting units (`PriceTicks`, `LotQty`, `UnixNanos`, `bps`), sign conventions, and complexity guarantees.

## 2. Hot-Path Zero-Allocation Audit (`GlobalAlloc` Gate)

- `tools/alloc-audit` wraps the global allocator in an atomic thread-local counter during steady-state hot-path benchmarks:
  - `L3SlabBook` / `L2Book` add, modify, cancel, and execute transitions;
  - `FixTagCursor` / `ITCH 5.0` / `CME SBE` packet decoding and stack order buffer formatting;
  - `PreTradeRiskGate::check_order` worst-case pending-exposure firewall evaluation;
  - `AsQuoteEngine`, `GlftQuoteEngine`, and `KalmanPairFilter` tick updates.
- Any unexpected heap allocation (`alloc_count > 0`) after arena warm-up fails CI immediately.

## 3. Property-Based Conservation Suites (`proptest`) & Criterion Benchmarks

- **Order-Book & Matching Conservation (`crates/stratyx-book/tests/proptest_matching.rs`):** Across randomized multi-command order streams (`Limit`, `Market`, `PostOnly`, `PostOnlySlide`, `IOC`, `FOK`, `Iceberg`, `TrailingStop`, `Cancel`):
  - `best_bid < best_ask` strictly holds whenever the continuous book is resting;
  - Sum of resting queue quantities at every price level equals `BookLevel.total_qty` identically;
  - Every executed maker fill equals the corresponding taker fill in `LotQty` and `PriceTicks`.
- **OMS, Multi-Currency Ledger & Pre-Trade Firewall (`crates/stratyx-oms/tests/proptest_ledger_and_risk.rs`):**
  - Exact equity conservation (`realized_pnl + unrealized_mtm - fees + rebates + funding`) across randomized multi-asset fills, FX updates, margin evaluations, and option expirations;
  - Non-bypassability of `max_position_qty` under arbitrary unacknowledged duplicate order bursts.
- **Optimal Execution Trajectories (`crates/stratyx-execution/tests/proptest_trajectories.rs`):**
  - Closed-form Almgren–Chriss discrete Euler–Lagrange optimality, monotonic convergence to TWAP as $\lambda \to 0^+$, and exact boundary inventory conservation for coupled cross-impact matrix schedules.
- **TCA & Alpha Overfitting Invariants (`crates/stratyx-analytics/tests/proptest_tca_and_alpha.rs`):**
  - Perold 4-part Implementation Shortfall exact telescoping conservation (`delay + realized + opportunity + fees == total`), `CVaR >= VaR` across arbitrary return series, and `PSR` / `DSR` / `CSCV-PBO` probability bounds.
- **Throughput & Tick-to-Trade Latency Benchmarks (`benches/`):** Criterion benchmarks in `crates/stratyx/benches/tick_to_trade.rs` (end-to-end wire-to-wire `ITCH 5.0 -> L3SlabBook -> Hawkes/Kalman/Avellaneda-Stoikov -> PreTradeRiskGate -> FIX 4.4`, `CME MDP 3.0 SBE` decode, `Almgren-Chriss`, and closed-loop reactive L3 MBO replay), `crates/stratyx-book/benches/orderbook.rs`, and `crates/stratyx-sim/benches/sweep.rs`.

## 4. Analytical & Published Reference Benchmarks

- **Almgren–Chriss (2000) & Coupled Matrix AC:** Closed-form $\sinh/\cosh$ and matrix spectral boundary value solutions verified against discrete Euler–Lagrange equations to `< 1e-10`.
- **Avellaneda–Stoikov (2008), GLFT (2013) & Barone-Adesi-Whaley (1987):** Quoting spreads, reservation prices, Gatheral SVI smiles, Black-76 Greeks, and American early-exercise premiums verified against analytical bounds.
- **Johansen (1991) VECM & Ozaki (1979) Hawkes MLE:** Trace/Max-Eigen statistics against Osterwald-Lenum 95% critical values and exact $O(N)$ recursive Hawkes point-process log-likelihood recovery.
- **Uniswap v3 Concentrated Liquidity & Milionis et al. (2022) LVR:** Multi-tick swap transitions, LP delta, and analytical vs. realized `LVR`.

## 5. Cross-Target Runtime Parity (Rust, Python `PyO3`, Node/WASM Worker)

Every release slice executes all 8 exit gates:
1. `cargo fmt --all -- --check`
2. `cargo run -p stratyx-codegen && python3 scripts/generate_types.py --check`
3. `cargo test --workspace --all-features`
4. `cargo clippy --workspace --all-targets --all-features -- -D warnings`
5. `cargo check -p stratyx-wasm --target wasm32-unknown-unknown` & `cargo check -p stratyx --no-default-features --target wasm32-unknown-unknown`
6. `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps`
7. `STRATYX_NO_BROWSER=1 pytest bindings/python/tests`
8. `bash bindings/wasm/build.sh && STRATYX_NO_BROWSER=1 node --test bindings/wasm/test/*.test.mjs`
