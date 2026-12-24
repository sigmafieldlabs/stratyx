import { datasets } from "stratyx";

const sniper = {
  ticks: 0,
  filledLots: 0,
  onBookTop(ctx, bbo) {
    this.ticks += 1;
    if (this.ticks % 8 !== 0) return;
    ctx.cancelAll();
    const edge = (bbo.microprice - bbo.mid) * 100.0;
    if (edge > 0.35 && ctx.inventoryLots < 40) {
      ctx.buyLimit(bbo.bid, 20, { postOnly: true });
    } else if (edge < -0.35 && ctx.inventoryLots > -40) {
      ctx.sellLimit(bbo.ask, 20, { postOnly: true });
    }
  },
  onFill(_oid, _side, _px, qty) {
    this.filledLots += Math.trunc(qty);
  },
};

const feed = datasets.l3EquityFeed();
const run = feed.replayCustom("MicropriceSniper", sniper);
console.log(run.text());
run.show();
const pnl = run.netPnlCash().toFixed(2);
console.log(`filled_lots=${sniper.filledLots} | net_pnl=$${pnl}`);
