import { ExecMethod, datasets } from "stratyx";

const feed = datasets.l3EquityFeed();
const mandate = datasets.executionMandate();

const cmp = feed.compareExecution(mandate, [
  ExecMethod.almgrenChriss(1e-4, 0.0),
  ExecMethod.almgrenChriss(1e-4, 0.004),
  ExecMethod.obizhaevaWang(0.18),
]);
console.log(cmp.text());
cmp.show();

for (const traj of JSON.parse(cmp.trajectoriesJson())) {
  const s = traj.child_trade_sizes;
  const lbl = traj.label.padEnd(26);
  const s1 = s[0].toFixed(1).padStart(7);
  const s5 = s[4].toFixed(1).padStart(6);
  const s10 = s[9].toFixed(1).padStart(7);
  console.log(`${lbl} | s1=${s1} s5=${s5} s10=${s10}`);
}
