import { Strategy, datasets, fitJohansen } from "stratyx";

const univ = datasets.ratesCreditRvUniverse();
const flat = univ.closePricesArray();
const nRows = univ.nPeriods() + 1;
const sub = [];
for (let r = 0; r < nRows; r += 1) {
  for (const c of [1, 2, 3, 4]) {
    sub.push(flat[r * 5 + c]);
  }
}

const joh = fitJohansen(nRows, 4, sub, 1);
const w = joh.dominant_weights;
console.log(
  `rank_95=${joh.cointegrating_rank_95} ` +
    `| trace0=${joh.trace_stats[0].toFixed(2)} ` +
    `(crit95=${joh.trace_crit_95[0].toFixed(2)})`,
);
console.log(
  `weights: UST10Y=${w[0].toFixed(3)} SOFR10Y=${w[1].toFixed(3)} ` +
    `CDXIG=${w[2].toFixed(3)} IGCORP=${w[3].toFixed(3)}`,
);

const bt = univ.backtest(
  Strategy.johansenBasket({
    lookbackBars: 60,
    entryZ: 2.2,
    exitZ: 0.4,
    grossLeverage: 1.0,
  }),
  { benchmark: "equal_weight" },
);
console.log(bt.text());
bt.show();
