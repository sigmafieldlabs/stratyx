import { Strategy, datasets } from "stratyx";

const univ = datasets.multiAssetUniverse();
const cmp = univ.compare([
  ["TSMOM 5d", Strategy.trendCarry({ lookbackBars: 5 })],
  ["TSMOM 15d", Strategy.trendCarry({ lookbackBars: 15 })],
  ["TSMOM 40d", Strategy.trendCarry({ lookbackBars: 40 })],
  ["Kalman 1.6z", Strategy.kalmanPairs({ entryZ: 1.6 })],
  ["Kalman 2.1z", Strategy.kalmanPairs({ entryZ: 2.1 })],
  ["PIT EPS L/S", Strategy.pitFactor("eps")],
]);
console.log(cmp.text());
cmp.show();

for (const c of JSON.parse(cmp.candidatesJson())) {
  const sr = c.annualized_sharpe.toFixed(2).padStart(5);
  const psr = (c.probabilistic_sharpe_prob * 100.0)
    .toFixed(1)
    .padStart(5);
  const dsr = (c.deflated_sharpe_prob * 100.0)
    .toFixed(1)
    .padStart(5);
  console.log(
    `${c.strategy_name.padEnd(11)} | sr=${sr} | psr=${psr}% | dsr=${dsr}%`,
  );
}
