import { Strategy, datasets } from "stratyx";

const universe = datasets.multiAssetUniverse();
const strategy = Strategy.pitFactor("eps", {
  quantileFraction: 0.25,
  grossLeverage: 1.0,
});
const run = universe.backtest(strategy, { benchmark: "SPY" });

const sr = run.annualizedSharpe().toFixed(2);
const dd = run.maxDrawdownPct().toFixed(2);
const cost = run.totalCostCash().toFixed(0);
const eq = run.finalEquity().toFixed(0);
console.log(
  `Sharpe: ${sr} | MaxDD: ${dd}% | Costs: $${cost} | Final: $${eq}`,
);
console.log(run.toText().trimEnd());
run.show();
