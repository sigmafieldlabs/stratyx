import { ExecMethod, OrderMandate, datasets } from "stratyx";

const feed = datasets.l3EquityFeed();
const mandate = OrderMandate.buy("AAPL", 50_000.0, {
  horizonMinutes: 30.0,
  slices: 10,
  arrivalPrice: 185.0,
  volatilityPerMin: 0.14,
  tempImpactEta: 2.5e-5,
  permImpactGamma: 4.0e-6,
});

const cmp = feed.compareExecution(mandate, [
  ExecMethod.twap(),
  ExecMethod.vwap(1.4),
]);
console.log(cmp.text());
cmp.show();

for (const traj of JSON.parse(cmp.trajectoriesJson())) {
  const s = traj.child_trade_sizes;
  const lbl = traj.label.padEnd(12);
  const o = s[0].toFixed(1).padStart(7);
  const m = s[4].toFixed(1).padStart(7);
  const c = s[9].toFixed(1).padStart(7);
  console.log(`${lbl} | open=${o} mid=${m} close=${c}`);
}
