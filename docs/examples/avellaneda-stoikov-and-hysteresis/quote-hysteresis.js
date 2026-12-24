import { Strategy, datasets } from "stratyx";

const feed = datasets.l3EquityFeed();
const runs = [];
for (const hTicks of [1, 2, 4]) {
  const spec = Strategy.avellanedaStoikov({
    riskAversionGamma: 0.05,
    volatilityTicks: 1.2,
    quoteLots: 25,
    hysteresisTicks: hTicks,
  });
  const run = feed.replay(spec);
  runs.push(run);
  const orders = JSON.parse(run.resultsJson()).orders_submitted;
  console.log(
    `hysteresis=${hTicks}t -> Orders: ${orders}` +
      ` | Fills: ${run.fillCount()}` +
      ` | End inv: ${run.finalInventoryLots()} lots` +
      ` | PnL: $${run.netPnlCash().toFixed(2)}`,
  );
}

runs[1].show();
