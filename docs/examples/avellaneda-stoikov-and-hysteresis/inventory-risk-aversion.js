import { Strategy, datasets } from "stratyx";

const feed = datasets.l3EquityFeed();
const runs = [];
for (const gamma of [0.01, 0.05, 0.12]) {
  const spec = Strategy.avellanedaStoikov({
    riskAversionGamma: gamma,
    quoteLots: 25,
    maxInventoryLots: 250,
    hysteresisTicks: 1,
  });
  const run = feed.replay(spec);
  runs.push(run);
  const maker = (run.makerFillRatio() * 100).toFixed(1);
  console.log(
    `gamma=${gamma.toFixed(2)} -> Fills: ${run.fillCount()}` +
      ` | Maker: ${maker}%` +
      ` | End inv: ${run.finalInventoryLots()} lots` +
      ` | PnL: $${run.netPnlCash().toFixed(2)}`,
  );
}

console.log(runs[1].toText().trimEnd());
runs[1].show();
