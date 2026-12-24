import { datasets } from "stratyx";

const feed = datasets.l3EquityFeed();
let stepU = 0;
const raw = feed.replayCustom("Unguarded Maker", (ctx, bbo) => {
  stepU += 1;
  if (stepU % 30 === 1) {
    ctx.cancelAll();
    ctx.buyLimit(bbo.bid, 20, { postOnly: true });
    ctx.sellLimit(bbo.ask, 20, { postOnly: true });
  }
});

let stepG = 0;
const safe = feed.replayCustom("Sweep-Guarded Maker", (ctx, bbo) => {
  stepG += 1;
  if (stepG % 15 === 1) {
    ctx.cancelAll();
    if (bbo.imbalance > -0.1 && ctx.inventoryLots < 40) {
      ctx.buyLimit(bbo.bid, 20, { postOnly: true });
    }
    if (bbo.imbalance < 0.1 && ctx.inventoryLots > -40) {
      ctx.sellLimit(bbo.ask, 20, { postOnly: true });
    }
  }
});

console.log(
  `Unguarded     -> Fills: ${raw.fillCount()}` +
    ` | Maker: ${(raw.makerFillRatio() * 100).toFixed(1)}%` +
    ` | Net PnL: $${raw.netPnlCash().toFixed(2)}`,
);
console.log(
  `Sweep-guarded -> Fills: ${safe.fillCount()}` +
    ` | Maker: ${(safe.makerFillRatio() * 100).toFixed(1)}%` +
    ` | Net PnL: $${safe.netPnlCash().toFixed(2)}`,
);
safe.show();
