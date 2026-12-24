import { Strategy, datasets } from "stratyx";

const universe = datasets.multiAssetUniverse();
const strategy = Strategy.trendCarry({
  lookbackBars: 40,
  carryWeight: 0.25,
  targetAnnualVol: 0.12,
});
const run = universe.backtest(strategy, { benchmark: "SPY" });

const sr = run.annualizedSharpe().toFixed(2);
const psr = (run.probabilisticSharpeProb() * 100).toFixed(1);
const dd = run.maxDrawdownPct().toFixed(2);
const eq = run.finalEquity().toFixed(0);
console.log(
  `Sharpe: ${sr} | PSR: ${psr}% | MaxDD: ${dd}% | Final: $${eq}`,
);
console.log(run.toText().trimEnd());
run.show();
