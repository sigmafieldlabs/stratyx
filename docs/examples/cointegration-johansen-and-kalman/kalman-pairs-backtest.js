import { Strategy, datasets } from "stratyx";

const univ = datasets.multiAssetUniverse();
const bt = univ.backtest(
  Strategy.kalmanPairs({
    entryZ: 1.9,
    exitZ: 0.4,
    stopZ: 4.2,
    grossLeverage: 0.8,
  }),
  { benchmark: "SPY" },
);
console.log(bt.text());
bt.show();
const sr = bt.annualizedSharpe().toFixed(2);
const psr = (bt.probabilisticSharpeProb() * 100.0).toFixed(1);
const cost = bt.totalCostCash().toFixed(2);
console.log(`sharpe=${sr} | psr=${psr}% | costs=$${cost}`);
