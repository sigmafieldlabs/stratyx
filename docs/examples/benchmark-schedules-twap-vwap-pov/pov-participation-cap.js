import { ExecMethod, OrderMandate, datasets } from "stratyx";

const feed = datasets.l3EquityFeed();
const mandate = OrderMandate.sell("AAPL", 40_000.0, {
  horizonMinutes: 40.0,
  slices: 8,
  arrivalPrice: 185.0,
  volatilityPerMin: 0.15,
  tempImpactEta: 3.0e-5,
  permImpactGamma: 5.0e-6,
});

const cmp = feed.compareExecution(mandate, [
  ExecMethod.twap(),
  ExecMethod.pov(0.12),
  ExecMethod.vwap(1.4),
]);
console.log(cmp.text());
cmp.show();

for (const traj of JSON.parse(cmp.trajectoriesJson())) {
  const lbl = traj.label.padEnd(12);
  const rem = traj.remaining_inventory[4].toFixed(1).padStart(8);
  const isBps = traj.expected_shortfall_bps.toFixed(2);
  console.log(`${lbl} | mid_rem=${rem} is=${isBps} bps`);
}
