<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/sigmafieldlabs/stratyx/main/docs/assets/stratyx-logo-dark.png">
  <img src="https://raw.githubusercontent.com/sigmafieldlabs/stratyx/main/docs/assets/stratyx-logo.png" alt="Stratyx" width="420">
</picture>

[![npm](https://img.shields.io/npm/v/stratyx)](https://www.npmjs.com/package/stratyx)
[![CI](https://github.com/sigmafieldlabs/stratyx/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/sigmafieldlabs/stratyx/actions/workflows/ci.yml)
[![Licence](https://img.shields.io/badge/licence-MIT%20OR%20Apache--2.0-blue)](#contributing-and-licence)
[![Homepage](https://img.shields.io/badge/homepage-sigmafield.app-0b7a75)](https://sigmafield.app/libraries/stratyx)

Stratyx is an institutional algorithmic trading and market-microstructure engine
written in Rust, compiled here to WebAssembly for browsers, Web Workers and
Node.js, with full TypeScript declarations included. It replays Level-3 order
books with queue-position depletion, solves single-asset and coupled
cross-impact matrix Almgren–Chriss execution mandates, calibrates Johansen
cointegrating baskets, Hawkes arrival intensities and SVI option smiles, runs
multi-asset backtest tournaments with `DSR`, `CSCV / PBO`, and walk-forward
validation, and attributes post-trade implementation shortfall across venues.

```sh
npm install stratyx
```

In Node.js the WebAssembly module initializes synchronously on import; in a
browser, import the default export too and call `await init()` once before using
the engine, or run everything off the main thread with `stratyx/client.js`.

**Sample reports**, built by the programs below from the bundled datasets:
[backtest](https://sigmafieldlabs.github.io/stratyx/reports/backtest.html) ·
[l3-backtest](https://sigmafieldlabs.github.io/stratyx/reports/l3-backtest.html) ·
[tournament](https://sigmafieldlabs.github.io/stratyx/reports/tournament.html) ·
[walk-forward](https://sigmafieldlabs.github.io/stratyx/reports/walk-forward.html) ·
[execution](https://sigmafieldlabs.github.io/stratyx/reports/execution.html) ·
[tca](https://sigmafieldlabs.github.io/stratyx/reports/tca.html)

## L3 market making and optimal execution

Replay a Level-3 Market-By-Order (`MBO`) feed or framed `Databento DBN v2`
`Uint8Array` under SEC Rule 15c3-5 / MiFID II pre-trade risk limits, then
compare agency execution algorithms and coupled cross-impact matrix baskets:

```js
import {
  ExecMethod,
  OrderMandate,
  RiskPolicy,
  Strategy,
  datasets,
} from "stratyx";

const feed = datasets.l3EquityFeed();

const replay = feed.replay(
  Strategy.avellanedaStoikov({ quoteLots: 20, riskAversionGamma: 0.05 }),
  RiskPolicy.create({ maxOrderLots: 250, maxPositionLots: 1_000 }),
);
replay.show();

const mandate = OrderMandate.buy("AAPL", 50_000, {
  horizonMinutes: 30,
  slices: 10,
  arrivalPrice: 185.0,
});
const frontier = feed.compareExecution(mandate, [
  ExecMethod.twap(),
  ExecMethod.vwap(1.2),
  ExecMethod.almgrenChriss(1e-4),
  ExecMethod.obizhaevaWang(0.15),
]);
frontier.show();

const basket = OrderMandate.solveBasket(["AAPL", "QQQ"], {
  initial_quantities: [25_000.0, 0.0],
  horizon_sec: 1800.0,
  steps: 10,
  risk_aversion: 2.5e-4,
  temp_impact_matrix: [4e-5, 0.0, 0.0, 8e-6],
  covariance_matrix: [0.04, 0.032, 0.032, 0.03],
  perm_impact_matrix: null,
});
basket.show();
```

Trajectories, equity curves, and coupled basket inventory matrices cross the
WebAssembly boundary directly as `Float64Array` views (`replay.midPriceArray()`,
`basket.inventoryMatrixArray()`, `backtest.equityCurveArray()`). Every workflow
output prints 80 columns wide via `${replay}` / `replay.toText()`, renders a
self-contained light/dark HTML5 + inline-SVG tearsheet via `replay.toHtml()`,
and opens via `replay.show()` (or `replay.show(container)` in the DOM). WASM
handles implement `[Symbol.dispose]` (`using feed = ...`) in addition to
`.free()`.

## Alpha tournaments, walk-forward validation and TCA

Evaluate multi-asset strategies with Deflated Sharpe Ratio (`DSR`),
Combinatorially Symmetric Cross-Validation (`CSCV / PBO`), rolling walk-forward
validation, and Perold 4-part Implementation Shortfall + MiFID II venue
scorecards:

```js
import { Strategy, Tca, datasets } from "stratyx";

const universe = datasets.multiAssetUniverse();
const candidates = [
  ["Kalman Pairs", Strategy.kalmanPairs()],
  ["Johansen VECM", Strategy.johansenBasket({ lookbackBars: 14 })],
  ["TSMOM + Carry", Strategy.trendCarry({ lookbackBars: 4 })],
  ["PIT EPS Factor", Strategy.pitFactor("eps")],
];

const tournament = universe.compare(candidates);
tournament.show();

const walkForward = universe.walkForward(
  { RollingWalkForward: { train_periods: 16, test_periods: 6 } },
  candidates,
);
walkForward.show();

const tca = Tca.fromFillsCsv(datasets.file("multi_venue_fills.csv"));
tca.show();
```

Top-level numerical functions—`fitJohansen(...)`, `fitHawkes(...)`,
`americanOptionBaw(...)`, `calibrateSviSmile(...)`, `almgrenChrissSchedule(...)`,
and `portfolioRiskMetrics(...)`—expose Stratyx's econometrics, derivatives,
execution, and tail-risk kernels directly in JavaScript and TypeScript.

## Custom strategies (event-driven L3 and causal / Float64Array backtests)

Author custom event-driven L3 strategies in JavaScript or TypeScript with
`feed.replayCustom` (passing either `(ctx, bbo) => ...` or a stateful
`{ onBookTop(ctx, bbo), onFill(orderId, side, price, qty) }` object), or write
zero-lookahead multi-asset strategies via `universe.customStrategy` /
`universe.backtestWeights` (with zero-copy `Float64Array` causal history views)
that plug directly into `universe.compare` (`DSR` & `CSCV / PBO`) and
`universe.walkForward`:

```js
import { Strategy, datasets } from "stratyx";

// 1. Event-driven custom L3 strategy inside the queue-aware FIFO simulator
const feed = datasets.l3EquityFeed();
const customL3 = feed.replayCustom("Custom Imbalance Maker", (ctx, bbo) => {
  ctx.cancelAll();
  if (bbo.imbalance > -0.35 && ctx.inventoryLots < 150) {
    ctx.buyLimit(bbo.bid, 20, { postOnly: true, postOnlySlide: true });
  }
  if (bbo.imbalance < 0.35 && ctx.inventoryLots > -150) {
    ctx.sellLimit(bbo.ask, 20, { postOnly: true, postOnlySlide: true });
  }
});
customL3.show();

// 2. Causal zero-lookahead multi-asset strategy entering a DSR & CSCV/PBO tournament
const universe = datasets.multiAssetUniverse();
const customAlpha = universe.customStrategy("PIT Value L/S", (ctx) => {
  const scores = ctx.symbols.map(
    (sym, i) => (ctx.fundamental(sym, "eps") ?? 0.0) / Math.max(ctx.closePrices[i], 1.0),
  );
  const mean = scores.reduce((a, b) => a + b, 0) / ctx.nAssets;
  const centered = scores.map((s) => s - mean);
  const gross = Math.max(centered.reduce((a, b) => a + Math.abs(b), 0), 1e-9);
  return centered.map((s) => s / gross);
});

const tournament = universe.compare([
  ["Custom PIT Value L/S", customAlpha],
  ["Kalman Pairs", Strategy.kalmanPairs()],
  ["Johansen VECM", Strategy.johansenBasket({ lookbackBars: 14 })],
]);
tournament.show();
```

For low-latency paper and live venue deployment across `Databento`, `Alpaca`,
`Interactive Brokers`, `Binance`, `Deribit`, `Hyperliquid` (`EIP-712`),
`Alloy EVM / Uniswap v3` (`EIP-1559`), and `FIX 4.2/4.4`, use the native Rust
`stratyx` OEMS (`LiveEngineRunner`).

## Off the main thread

`stratyx/client.js` runs L3 replays, multi-asset tournaments, walk-forward
optimizations, coupled basket execution solvers, and TCA audits inside
`stratyx/worker.js` (Web Worker in browsers, `node:worker_threads` in Node.js),
transferring `Float64Array` buffers with zero structured-clone copies and
rehydrating multi-issue `ValidationError`s across the worker boundary:

```ts
import { StratyxWorkerClient } from "stratyx/client.js";
import { Strategy } from "stratyx";

const client = await StratyxWorkerClient.create(
  new URL("stratyx/worker.js", import.meta.url),
);
const replay = await client.replayL3({
  strategy: Strategy.avellanedaStoikov({ quoteLots: 15 }),
});
console.log(replay.netPnlCash, replay.midPrices); // Float64Array
await client.terminate();
```

## What is included

- **L3 order books & microstructure:** 65,536-tick bitmap + intrusive `OrderSlab`
  L3 book, `FIFO` and `CME Pro-Rata + Top` matching, contingent stop/trailing
  triggers, `Post-Only` 1-tick sliding, `NYSE`/`CME`/`Eurex`/`LSE`/`FX`/`Crypto`
  calendars, `LULD` bands, `Reg SHO` circuit breakers, and 9 bar clocks
- **Econometrics, options & DeFi:** `Kalman` dynamic pairs, `Johansen` ($N \ge 2$)
  VECM cointegration, Ozaki $O(N)$ `Hawkes` MLE, Gatheral Raw-`SVI` smile
  calibration, `Black-76` & American `BAW` options, and concentrated
  `Uniswap v3/v4` AMM + `LVR` modeling
- **Execution, risk & TCA:** single-asset & coupled cross-impact matrix
  `Almgren–Chriss`, `Obizhaeva–Wang`, `TWAP`, U-shape `VWAP`, `POV`, SEC 15c3-5
  / MiFID II `RiskPolicy`, `Holdout` / `RollingWalkForward` /
  `AnchoredWalkForward`, `PSR`/`DSR`/`CSCV-PBO`, `Sortino`/`Calmar`/`VaR`/`CVaR`
  / `Cornish-Fisher VaR`, and Perold 4-part TCA + MiFID II venue scorecards

## Documentation

[Repository](https://github.com/sigmafieldlabs/stratyx) ·
[Architecture](https://github.com/sigmafieldlabs/stratyx/blob/main/ARCHITECTURE.md) ·
[Module map](https://github.com/sigmafieldlabs/stratyx/blob/main/docs/02-module-map.md) ·
[Testing](https://github.com/sigmafieldlabs/stratyx/blob/main/docs/03-testing.md) ·
[JSON Schemas](https://github.com/sigmafieldlabs/stratyx/tree/main/schema)

## Contributing and licence

Licensed under either of the
[Apache Licence, Version 2.0](https://github.com/sigmafieldlabs/stratyx/blob/main/LICENSE-APACHE)
or the
[MIT Licence](https://github.com/sigmafieldlabs/stratyx/blob/main/LICENSE-MIT),
at your option. Stratyx provides quantitative trading, market-microstructure
simulation, and execution analysis tools only. It is not investment advice.
