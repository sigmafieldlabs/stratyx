import { datasets } from "stratyx";

const feed = datasets.l3EquityFeed();
let steps = 0;
let buyTilt = 0;
let sellTilt = 0;
let sample = "";

feed.replayCustom("Microprice Audit", (_ctx, bbo) => {
  steps += 1;
  if (bbo.imbalance > 0.15) {
    buyTilt += 1;
    if (!sample) {
      const imb =
        (bbo.imbalance >= 0 ? "+" : "") + bbo.imbalance.toFixed(3);
      sample =
        `Bid $${bbo.bid.toFixed(2)} x ${bbo.bidQty}` +
        ` | Ask $${bbo.ask.toFixed(2)} x ${bbo.askQty}` +
        ` | Mid $${bbo.mid.toFixed(4)}` +
        ` | Micro $${bbo.microprice.toFixed(4)}` +
        ` | Imb ${imb}`;
    }
  } else if (bbo.imbalance < -0.15) {
    sellTilt += 1;
  }
});

console.log(
  `BBO updates: ${steps}` +
    ` | Buy-tilted: ${buyTilt} | Sell-tilted: ${sellTilt}`,
);
console.log(sample);
