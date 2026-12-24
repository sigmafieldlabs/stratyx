import { Strategy, datasets } from "stratyx";

const feed = datasets.l3EquityFeed();
const strategy = Strategy.avellanedaStoikov({
  riskAversionGamma: 0.05,
  quoteLots: 25,
  maxInventoryLots: 250,
  hysteresisTicks: 1,
});
const run = feed.replay(strategy);

const pnl = run.netPnlCash().toFixed(2);
const maker = (run.makerFillRatio() * 100).toFixed(1);
console.log(
  `Net PnL: $${pnl} | Fills: ${run.fillCount()}` +
    ` | Maker: ${maker}% | End inv: ${run.finalInventoryLots()} lots`,
);
console.log(run.toText().trimEnd());
run.show();
