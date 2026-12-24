# Performance

Stratyx runs the same fixed-point Rust engine natively, inside Python (`PyO3` `abi3`, releasing the
GIL on batch simulations), and in browser or Node.js WebAssembly (`wasm32-unknown-unknown`, under a
hard `2.5 MiB` gzipped bundle budget enforced in CI).

## Hot-path architectural invariants

1. **Zero heap allocations on the tick-to-trade loop:** `L3SlabBook` pre-allocates a contiguous
   `Vec<OrderNode>` slab, flat `PriceLadder` arrays, and an open-addressed power-of-two `OrderId`
   hash table at startup. `AddOrder`, `ModifyOrder`, `CancelOrder`, and `ExecuteOrder` mutate
   `u32` slab indices in $O(1)$ amortized time with `0` allocator calls.
2. **Exact integer prices and quantities:** Every order book, matching engine, risk gate, and OMS
   state machine operates on `PriceTicks(i64)`, `LotQty(i64)`, `Bps(i32)`, and `UnixNanos(u64)`.
   Floating-point arithmetic is confined strictly to analytical solvers (Almgren–Chriss, SVI,
   Johansen VECM, Hawkes MLE) and post-simulation tearsheet statistics.
3. **Stack-allocated identifiers & bitmask risk gates:** `SymbolId` packs up to 15 ASCII bytes into
   a `Copy` 16-byte value (`0` `String` clones), and `PreTradeRiskGate` (`SEC Rule 15c3-5`)
   evaluates clip size, net inventory, fat-finger price collars, and drawdown circuit breakers in a
   single branch-minimal pass returning a `RiskRejectMask(u16)`.

---

## Measured Criterion benchmarks (Apple M2, single thread, `rustc --release`)

Reproduce locally via:

```sh
cargo bench -p stratyx-book --bench orderbook
cargo bench -p stratyx-book --bench sweep
cargo bench -p stratyx --bench tick_to_trade
```

| Subsystem | Operation | Median (`p50`) | Tail / Throughput |
| --- | --- | --- | --- |
| Wire protocol decode | `CME iLink3 / MDP 3.0 SBE` header + book level decode | `4.0 ns` | `~250M` msgs/sec |
| Wire protocol decode | `NASDAQ MoldUDP64 + ITCH 5.0` frame & `AddOrder` decode | `7.2 ns` | `~138M` msgs/sec |
| Level-3 order book | `L3SlabBook` `Add` / `Execute` / `Cancel` cycle (`10,000` ops) | `6.8 ns / op` | `~147M` ops/sec (`0` allocs) |
| Matching engine | Aggressive 8-level `FIFO` price-time sweep + `STP` | `271 ns` | Full 8-level depth walk |
| Contingent orders | OCO / trailing-stop check on top-of-book tick | `4.1 ns` | Zero-alloc trigger check |
| **In-memory tick-to-trade** | **`ITCH` decode -> `L3SlabBook` -> `OFI` + `Avellaneda–Stoikov` -> `15c3-5` risk gate -> `FIX 4.2` encode** | **`205 ns`** | **`p99 = 264 ns` (`0` heap allocs)** |
| Optimal execution | 50-slice `Almgren–Chriss` hyperbolic inventory trajectory | `689 ns` | Exact closed-form $\sinh/\cosh$ |
| Closed-loop L3 sim | Full reactive `610`-event `AAPL` L3 queue-aware session | `697 µs` | `~875,000` L3 events/sec |
| Alpha tournament | `24`-candidate multi-asset vector sweep (`square-root` impact + `PSR`/`DSR`) | `58.9 µs` | `2.45 µs` per strategy |
| Walk-forward OOS | `24`-candidate rolling `Walk-Forward` out-of-sample tournament | `428 µs` | Zero-lookahead fold selection |

> [!NOTE]
> The `205 ns` (`p50`) / `264 ns` (`p99`) tick-to-trade benchmark measures the **in-memory engine
> pipeline** from raw wire bytes to encoded outbound `FIX` bytes (`HdrLatencyHistogram` across
> `50,000` warmup + `200,000` measured iterations). Production wire-to-wire latency additionally
> includes NIC/kernel or kernel-bypass (`Solarflare ef_vi` / `DPDK`) socket transit.

---

## Algorithmic complexity summary

- **L3 book mutations (`L3SlabBook`):** $O(1)$ expected time per `Add`, `Modify`, `Cancel`, or
  resting `Execute`; $O(K)$ across $K$ swept resting orders during an aggressive multi-level market
  sweep.
- **9-clock bar aggregation (`BarAggregator`):** $O(1)$ streaming state update per trade print.
- **Univariate exponential Hawkes MLE (`fit_hawkes_mle`):** $O(N)$ exact recursive Ozaki
  log-likelihood and gradient evaluation per L-BFGS/Newton step (versus $O(N^2)$ naive pairwise
  summation).
- **Coupled multi-asset basket Almgren–Chriss (`solve_basket_execution`):** $O(K \cdot N^3)$ block
  tridiagonal Thomas matrix sweep across $K$ time slices and $N$ correlated assets.
- **`CSCV` Probability of Backtest Overfitting (`Universe::compare`):** Partitions the $T \times M$
  candidate return matrix into $S$ sub-matrices and evaluates $\binom{S}{S/2}$ combinatorially
  symmetric train/test splits in vectorized contiguous slices.
