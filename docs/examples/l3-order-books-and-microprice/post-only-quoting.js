import { datasets } from "stratyx";

const feed = datasets.l3EquityFeed();
let stepP = 0;
const maker = feed.replayCustom("Post-Only Maker", (ctx, bbo) => {
  stepP += 1;
  if (stepP % 25 === 1) {
    ctx.cancelAll();
    if (bbo.microprice >= bbo.mid && ctx.inventoryLots < 60) {
      ctx.buyLimit(bbo.bid, 20, { postOnly: true });
    }
    if (bbo.microprice <= bbo.mid && ctx.inventoryLots > -60) {
      ctx.sellLimit(bbo.ask, 20, { postOnly: true });
    }
  }
});

let stepC = 0;
const guard = feed.replayCustom("Crossing Guard", (ctx, bbo) => {
  stepC += 1;
  if (stepC % 40 === 1) {
    ctx.buyLimit(bbo.ask, 20, { postOnly: true });
  }
});

const ratio = (maker.makerFillRatio() * 100).toFixed(1);
console.log(
  `Passive post-only -> Fills: ${maker.fillCount()}` +
    ` | Maker: ${ratio}% | Net PnL: $${maker.netPnlCash().toFixed(2)}`,
);
console.log(
  `Marketable post-only fills (rejected at touch): ${guard.fillCount()}`,
);
maker.show();
