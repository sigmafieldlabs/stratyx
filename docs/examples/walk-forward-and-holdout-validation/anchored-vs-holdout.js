import { Strategy, datasets } from "stratyx";

const univ = datasets.multiAssetUniverse();
const candidates = [
  ["TSMOM 10d", Strategy.trendCarry({ lookbackBars: 10 })],
  ["TSMOM 30d", Strategy.trendCarry({ lookbackBars: 30 })],
  ["Kalman 1.9z", Strategy.kalmanPairs({ entryZ: 1.9 })],
  ["PIT EPS L/S", Strategy.pitFactor("eps")],
];

const holdout = univ.walkForward(
  { Holdout: { train_periods: 520 } },
  candidates,
);
const anchored = univ.walkForward(
  {
    AnchoredWalkForward: {
      initial_train_periods: 360,
      test_periods: 130,
    },
  },
  candidates,
);
for (const [tag, run] of [
  ["Holdout", holdout],
  ["Anchored", anchored],
]) {
  const isSr = run.meanIsSharpe().toFixed(2);
  const oosSr = run.oosSharpe().toFixed(2);
  const ret = run.sharpeRetentionRatio().toFixed(2);
  console.log(
    `${tag.padEnd(8)} | is=${isSr} | oos=${oosSr} | ret=${ret}`,
  );
}
console.log(anchored.text());
anchored.show();
