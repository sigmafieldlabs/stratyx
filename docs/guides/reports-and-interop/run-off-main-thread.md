---
description: Execute L3 queue replays, zero-copy Float64Array weight backtests, CSCV tournaments and walk-forward audits off the UI thread with StratyxWorkerClient.
---

# Run simulations off the main thread

> [!NOTE]
> `StratyxWorkerClient` (`stratyx/client.js`) and its companion WebAssembly worker host (`stratyx/worker.js`) are specific to the JavaScript and TypeScript package. They abstract Browser Web Workers (`new Worker(url, { type: "module" })`) and Node.js `node:worker_threads` behind a single typed `Promise` interface.

Running a `1,000`-bar multi-strategy `CSCV / PBO` combinatorially symmetric tournament or a dense Level-3 Market-By-Order simulation on a browser's main UI thread blocks `requestAnimationFrame` painting and pointer events. `StratyxWorkerClient` moves the entire WebAssembly engine into a dedicated background worker and transfers `Float64Array` result buffers back with zero structured-clone serialization copies.

## Replay L3 books and transfer `Float64Array` weights zero-copy

Call `await StratyxWorkerClient.create()` to spawn and initialize the worker. When calling `worker.backtestWeights`, passing `transferWeights: true` alongside a `Float64Array` moves ownership of the underlying `ArrayBuffer` across the worker channel in $O(1)$ time—detaching the sender's buffer (`weights.byteLength` drops to `0`) while returning `equityCurve` and `netReturns` as transferred `Float64Array` views. Always call `await worker.terminate()` inside a `finally` block so Node.js processes exit cleanly and browser tabs release WebAssembly linear memory.

[worker-replay.js](../../examples/run-off-main-thread/worker-replay.js)

Inside the worker (`Stratyx 0.1.0`), `replayL3` processes the bundled `AAPL` Level-3 session (`18` fills, `100.0%` passive maker share, `$26.30` net P&L) and transfers back the `605`-point midprice `Float64Array`. Next, `backtestWeights` transfers the `41,720`-byte (`1,043` periods $\times$ `5` assets $\times$ `8` bytes) `Float64Array` weight matrix directly into the worker (`41720 -> 0` bytes on the caller thread) and returns the `1,044`-point equity curve ending at `$2,283,764.51` (`1.44` annualized Sharpe).

## Run concurrent tournaments, walk-forward folds and TCA

Pass an explicit module URL (`new URL("./stratyx/worker.js", import.meta.url)`) when your bundler or self-hosted static asset layout places `worker.js` at a custom path. Because `StratyxWorkerClient` multiplexes requests by monotonic message IDs, you can pipeline multiple heavy audits via `Promise.all` and await their structured responses together.

[worker-tournament.js](../../examples/run-off-main-thread/worker-tournament.js)

The three pipelined requests complete in sequence inside the background worker without touching the main thread:

- **`backtestTournament`:** Evaluates all `3` candidate strategies and computes a `94.4%` Combinatorially Symmetric Cross-Validation Probability of Backtest Overfitting (`PBO`), signaling heavy in-sample rank dispersion across the heterogeneous candidate set.
- **`walkForward`:** Runs a `3`-fold rolling out-of-sample validation (`500` train bars, `250` test bars), retaining `0.44` out-of-sample Sharpe against `0.11` mean in-sample Sharpe (`401.9%` retention ratio).
- **`evaluateTca`:** Reconciles the bundled multi-venue execution blotter (`2.02` bps / `$279.70` total Implementation Shortfall across `4` venues).

> [!TIP]
> Domain validation failures inside the worker are rehydrated on the caller thread as typed `ValidationError` instances carrying `.issues` (`Array<{ path: string; message: string }>`), so form inputs in a web trading workstation can highlight every invalid field path identically to synchronous calls.
