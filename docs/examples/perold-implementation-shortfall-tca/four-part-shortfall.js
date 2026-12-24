import { Tca } from "stratyx";

const res = Tca.evaluate({
  side: "Buy",
  target_qty: 10_000.0,
  executed_qty: 10_000.0,
  decision_price: 185.0,
  arrival_price: 185.06,
  avg_fill_price: 185.19,
  horizon_close_price: 185.35,
  explicit_fees_cash: 125.0,
});

const fmt = (v) => v.toFixed(2).padStart(8);
console.log(`delay_cost        : $${fmt(res.delay_cost_cash)}`);
console.log(`execution_impact  : $${fmt(res.execution_impact_cash)}`);
console.log(`explicit_fees     : $${fmt(res.explicit_fees_cash)}`);
console.log(`opportunity_cost  : $${fmt(res.opportunity_cost_cash)}`);
console.log(
  `total_shortfall   : $${fmt(res.total_shortfall_cash)} ` +
    `(${res.total_shortfall_bps.toFixed(2)} bps)`,
);
