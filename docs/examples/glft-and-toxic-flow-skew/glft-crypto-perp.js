import { Strategy, datasets } from "stratyx";

const perpFeed = datasets.l3CryptoPerpFeed();
const spec = Strategy.glft({
  gamma: 0.6,
  sigmaTicks: 0.8,
  intensityA: 2.0,
  kappa: 1.2,
  quoteLots: 15,
  maxInventoryLots: 60,
});
const run = perpFeed.replay(spec);

const maker = (run.makerFillRatio() * 100).toFixed(1);
console.log(
  `${perpFeed.symbol()} GLFT -> Fills: ${run.fillCount()}` +
    ` | Maker: ${maker}%` +
    ` | End inv: ${run.finalInventoryLots()} lots` +
    ` | PnL: $${run.netPnlCash().toFixed(2)}`,
);
console.log(run.toText().trimEnd());
run.show();
