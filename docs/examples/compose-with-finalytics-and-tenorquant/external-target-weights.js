import { calibrateSviSmile, datasets } from "stratyx";

const universe = datasets.multiAssetUniverse();
const growthW = [0.22, 0.20, 0.14, 0.22, 0.22];
const defensiveW = [0.18, 0.12, 0.34, 0.26, 0.10];
const weights = [];
for (let t = 0; t < universe.nPeriods(); t += 1) {
  weights.push(Math.floor(t / 63) % 2 === 0 ? growthW : defensiveW);
}

const bt = universe.backtestWeights("External CVaR Targets", weights, {
  benchmark: "SPY",
});
bt.show();
console.log(
  `Target-Weight Bridge: equity=$${bt.finalEquity().toFixed(2)} ` +
    `sharpe=${bt.annualizedSharpe().toFixed(2)} ` +
    `max_dd=${bt.maxDrawdownPct().toFixed(2)}% ` +
    `cost=$${bt.totalCostCash().toFixed(2)}`,
);

const quotes = [
  [17000.0, 0.268],
  [17750.0, 0.236],
  [18500.0, 0.212],
  [19250.0, 0.201],
  [20000.0, 0.198],
];
const strikes = [17500.0, 18500.0, 19500.0];
const vols = calibrateSviSmile(18500.0, 0.25, quotes, strikes);
const sviParts = strikes.map(
  (k, i) => `K=$${(k / 100).toFixed(0)}->IV=${(vols[i] * 100).toFixed(2)}%`,
);
console.log(`SVI Vol-Surface Bridge: ${sviParts.join(" ")}`);
bt.free();
universe.free();
