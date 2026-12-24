import { Feed } from "stratyx";

function runRace(signalNs) {
  const csvText = `ts_ns,action,symbol,order_id,side,price,qty
1000000,add,AAPL,1,Buy,185.00,50
1002000,add,AAPL,2,Sell,185.04,50
${signalNs},add,AAPL,3,Sell,185.02,200
1090000,execute,AAPL,1,Sell,185.00,120
1150000,add,AAPL,4,Buy,184.92,100
1160000,add,AAPL,5,Sell,184.96,100
`;
  const feed = Feed.fromL3Csv(csvText, 100.0);
  let step = 0;
  return feed.replayCustom("Cancel Race", (ctx, bbo) => {
    step += 1;
    if (step === 1) {
      ctx.buyLimit(bbo.bid, 25, { postOnly: true });
    } else if (step === 2) {
      ctx.cancelAll();
    }
  });
}

const fmt = (n) => (n >= 0 ? "+" : "") + n.toFixed(2);
const early = runRace(1040000);
const late = runRace(1070000);
console.log(
  `Early cancel (1040us) -> Fills: ${early.fillCount()}` +
    ` | CancelRejects: ${early.cancelRejectRaces()}` +
    ` | PnL: ${fmt(early.netPnlCash())}`,
);
console.log(
  `Late cancel  (1070us) -> Fills: ${late.fillCount()}` +
    ` | CancelRejects: ${late.cancelRejectRaces()}` +
    ` | PnL: ${fmt(late.netPnlCash())}`,
);
