import { ExecMethod, datasets } from "stratyx";

const feed = datasets.l3EquityFeed();
const mandate = datasets.executionMandate();
const methods = [
  ExecMethod.twap(),
  ExecMethod.vwap(1.2),
  ExecMethod.almgrenChriss(0.0001, 0.0),
  ExecMethod.obizhaevaWang(0.15),
];
const frontier = feed.compareExecution(mandate, methods);

for (const row of JSON.parse(frontier.trajectoriesJson())) {
  const isBps = row.expected_shortfall_bps.toFixed(2);
  const stdBps = row.timing_risk_std_bps.toFixed(2);
  console.log(`${row.label}: IS ${isBps} bps | Std ${stdBps} bps`);
}
console.log(frontier.toText().trimEnd());
frontier.show();
