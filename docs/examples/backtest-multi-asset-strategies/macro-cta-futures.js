import { Strategy, datasets } from "stratyx";

const univ = datasets.multiAssetMacroFuturesUniverse();
const bt = univ.backtest(
  Strategy.trendCarry({
    lookbackBars: 20,
    carryWeight: 0.3,
    targetAnnualVol: 0.12,
  }),
  { benchmark: "equal_weight" },
);
console.log(bt.text());
bt.show();
const eq = bt.finalEquity().toFixed(2);
const sr = bt.annualizedSharpe().toFixed(2);
const dd = bt.maxDrawdownPct().toFixed(2);
console.log(`equity=$${eq} | sharpe=${sr} | max_dd=${dd}%`);
