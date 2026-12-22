# Stratyx Documentation

Technical specification, architectural principles, module map, verification strategy, implementation roadmap, and academic references for **Stratyx**.

## Contents

1. **[00 — Vision and Scope](00-vision-scope.md):** Target desks, strategy spectrum, asset classes, language surfaces, and desk-readiness criteria.
2. **[01 — Architecture](01-architecture.md):** Three-tier public/private boundary, dual-speed simulation design, fixed-point microstructure conventions, and decoupled `Finalytics` / `TenorQuant` trait bridges.
3. **[02 — Module Map](02-module-map.md):** Complete crate-by-crate and submodule responsibility catalog across all 14 workspace crates.
4. **[03 — Testing and Verification](03-testing.md):** Zero-allocation `GlobalAlloc` CI gates, queue-depletion & accounting invariants, property testing, and cross-language Rust/Python/WASM parity.
5. **[04 — Roadmap (`P0`–`P9`)](04-roadmap.md):** Phased dependency-ordered implementation plan, slice IDs, scope, and quantitative exit gates.
6. **[05 — References](05-references.md):** Foundational market microstructure, optimal execution, market making, econometrics, machine learning, and regulatory literature implemented in Stratyx.
