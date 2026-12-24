import { Strategy, datasets } from "stratyx";

const univ = datasets.multiAssetUniverse();
const candidates = [
  ["TSMOM 10d", Strategy.trendCarry({ lookbackBars: 10 })],
  ["TSMOM 30d", Strategy.trendCarry({ lookbackBars: 30 })],
  ["Kalman 1.9z", Strategy.kalmanPairs({ entryZ: 1.9 })],
  ["PIT EPS L/S", Strategy.pitFactor("eps")],
];

const wf = univ.walkForward(
  { RollingWalkForward: { train_periods: 252, test_periods: 126 } },
  candidates,
);
console.log(wf.text());
wf.show();
const folds = JSON.parse(wf.foldsJson());
const isSr = wf.meanIsSharpe().toFixed(2);
const oosSr = wf.oosSharpe().toFixed(2);
const ret = wf.sharpeRetentionRatio().toFixed(2);
console.log(
  `folds=${folds.length} | mean_is=${isSr} | oos=${oosSr} | retention=${ret}`,
);
