import {
  ExecMethod,
  almgrenChrissSchedule,
  datasets,
} from "stratyx";

for (const [tag, lam] of [
  ["1e-06", 1e-6],
  ["1e-04", 1e-4],
  ["5e-04", 5e-4],
]) {
  const inv = almgrenChrissSchedule(
    50_000.0,
    30.0,
    6,
    0.14,
    2.5e-5,
    lam,
  );
  const firstPct = (((inv[0] - inv[1]) / inv[0]) * 100.0)
    .toFixed(1)
    .padStart(5);
  const midInv = inv[3].toFixed(0).padStart(7);
  console.log(
    `lambda=${tag} | slice1=${firstPct}% | mid_inv=${midInv}`,
  );
}

const feed = datasets.l3EquityFeed();
const mandate = datasets.executionMandate();
const cmp = feed.compareExecution(mandate, [
  ExecMethod.almgrenChriss(1e-6, 0.0),
  ExecMethod.almgrenChriss(1e-4, 0.0),
  ExecMethod.almgrenChriss(5e-4, 0.0),
]);
console.log(cmp.text());
cmp.show();
