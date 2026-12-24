import { datasets } from "stratyx";

const maker = {
  steps: 0,
  fills: 0,
  toxEma: 0.0,
  onBookTop(ctx, bbo) {
    this.toxEma = 0.85 * this.toxEma + 0.15 * Math.abs(bbo.imbalance);
    this.steps += 1;
    if (this.steps % 6 !== 0) return;
    ctx.cancelAll();
    const widen = this.toxEma > 0.3 ? 0.02 : 0.0;
    if (ctx.inventoryLots < 60) {
      ctx.buyLimit(bbo.bid - widen, 15, { postOnly: true });
    }
    if (ctx.inventoryLots > -60) {
      ctx.sellLimit(bbo.ask + widen, 15, { postOnly: true });
    }
  },
  onFill() {
    this.fills += 1;
  },
};

const feed = datasets.l3EquityFeed();
const run = feed.replayCustom("VpinToxicityMaker", maker);
console.log(run.text());
run.show();
console.log(
  `tracked_fills=${maker.fills} | final_tox=${maker.toxEma.toFixed(3)}`,
);
