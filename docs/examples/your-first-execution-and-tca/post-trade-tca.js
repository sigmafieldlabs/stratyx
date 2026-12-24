import { datasets } from "stratyx";

const tca = datasets.sampleFillsTca();
const sf = JSON.parse(tca.shortfallJson());
console.log(
  `Delay: $${sf.delay_cost_cash.toFixed(2)}` +
    ` | Impact: $${sf.execution_impact_cash.toFixed(2)}` +
    ` | Fees: $${sf.explicit_fees_cash.toFixed(2)}` +
    ` | Opp: $${sf.opportunity_cost_cash.toFixed(2)}`,
);
for (const v of JSON.parse(tca.venueScorecardsJson())) {
  const reb = v.net_rebate_bps.toFixed(2);
  const net = v.net_markout_1s_bps.toFixed(2);
  console.log(
    `${v.venue}: ${v.fill_count} fills` +
      ` | Rebate ${reb} bps | Net +1s ${net} bps`,
  );
}
console.log(tca.toText().trimEnd());
tca.show();
