import { Strategy, datasets } from "stratyx";

const univ = datasets.ratesCreditRvUniverse();
const bt = univ.backtest(
  Strategy.johansenBasket({
    lookbackBars: 45,
    entryZ: 1.8,
    exitZ: 0.35,
    grossLeverage: 1.2,
  }),
  { benchmark: "equal_weight" },
);
console.log(bt.text());
bt.show();
const nSym = univ.symbols().length;
const cost = bt.totalCostCash().toFixed(2);
console.log(
  `assets=${nSym} | periods=${univ.nPeriods()} | costs=$${cost}`,
);
