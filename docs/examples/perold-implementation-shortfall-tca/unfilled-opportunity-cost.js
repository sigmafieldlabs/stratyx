import { Tca } from "stratyx";

const cases = [
  ["Full Fill", 10_000.0, 185.2, 140.0],
  ["Passive 60%", 6_000.0, 185.03, -36.0],
];

for (const [label, execQty, avgPx, fees] of cases) {
  const r = Tca.evaluate({
    side: "Buy",
    target_qty: 10_000.0,
    executed_qty: execQty,
    decision_price: 185.0,
    arrival_price: 185.04,
    avg_fill_price: avgPx,
    horizon_close_price: 185.8,
    explicit_fees_cash: fees,
  });
  const imp = r.execution_impact_cash.toFixed(2).padStart(7);
  const opp = r.opportunity_cost_cash.toFixed(2).padStart(7);
  const tot = r.total_shortfall_bps.toFixed(2).padStart(5);
  console.log(
    `${label.padEnd(11)} | impact=$${imp} | opp=$${opp} | total=${tot} bps`,
  );
}
