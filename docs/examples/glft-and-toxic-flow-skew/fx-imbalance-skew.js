import { Strategy, datasets } from "stratyx";

const fxFeed = datasets.l3FxSpotFeed();
const glft = fxFeed.replay(
  Strategy.glft({
    gamma: 0.8,
    sigmaTicks: 0.5,
    intensityA: 2.5,
    kappa: 1.5,
    quoteLots: 20,
    maxInventoryLots: 80,
  }),
);

let step = 0;
const custom = fxFeed.replayCustom("FX Imbalance Skew", (ctx, bbo) => {
  step += 1;
  if (step % 12 !== 1) return;
  ctx.cancelAll();
  const bidOff = bbo.imbalance < -0.1 ? 1 : 0;
  const askOff = bbo.imbalance > 0.1 ? 1 : 0;
  const bidPx = (bbo.bidTicks - bidOff) / 100000.0;
  const askPx = (bbo.askTicks + askOff) / 100000.0;
  if (ctx.inventoryLots < 60) {
    ctx.buyLimit(bidPx, 20, { postOnly: true });
  }
  if (ctx.inventoryLots > -60) {
    ctx.sellLimit(askPx, 20, { postOnly: true });
  }
});

for (const [label, run] of [
  ["EURUSD GLFT  ", glft],
  ["EURUSD Skewed", custom],
]) {
  const pnl =
    (run.netPnlCash() >= 0 ? "+" : "") + run.netPnlCash().toFixed(4);
  console.log(
    `${label} -> Fills: ${run.fillCount()}` +
      ` | End inv: ${run.finalInventoryLots()} lots | PnL: ${pnl}`,
  );
}
