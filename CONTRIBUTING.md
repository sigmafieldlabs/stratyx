# Contributing to Stratyx

Thank you for your interest in contributing to **Stratyx**, the institutional algorithmic trading, market microstructure, optimal execution, and quantitative strategy engine powering **SigmaField Trading**.

## Core Engineering Rules

1. **Zero `unsafe` Code:** `unsafe_code = "forbid"` is enforced across all workspace crates.
2. **Panic-Free Hot & Cold Paths:** `unwrap()`, `expect()`, `panic!()`, `todo!()`, `unimplemented!()`, `dbg!()`, `println!()`, and `eprintln!()` are denied by Clippy across both library and test targets. Fallible operations return `stratyx_core::Result<T>` with structured context or `ValidationReport`.
3. **WebAssembly Purity in Computational Crates:** `stratyx-core`, `stratyx-book`, `stratyx-data`, `stratyx-signals`, `stratyx-execution`, `stratyx-oms`, `stratyx-strategy`, `stratyx-sim`, `stratyx-analytics`, `stratyx-reports`, and `stratyx-wire` must compile cleanly for `wasm32-unknown-unknown` with zero OS, file, socket, environment, or async-runtime dependencies.
4. **Zero Hot-Path Heap Allocations:** Order-book updates, wire framing, pre-trade risk checks, and tick-to-trade strategy callbacks operate on pre-allocated slabs, ring arrays, and stack state machines.
5. **No Hardcoded Credentials or Vendor API Churn:** Live gateways in `stratyx-live` target open protocols (`FIX 4.2/4.4`, generic WebSocket/HTTPS transports) and caller-supplied traits (`MarketDataFeed`, `ExecutionGateway`). Test fixtures use deterministic synthetic streams or public-domain protocol samples.

## Verification Checklist Before Opening a Pull Request

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo check -p stratyx-wasm --target wasm32-unknown-unknown
cargo doc --workspace --no-deps
```

## Licensing

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in Stratyx shall be dual-licensed under `MIT OR Apache-2.0`, without any additional terms or conditions.
