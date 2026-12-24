import { RiskPolicy, Strategy, datasets } from "stratyx";

const feed = datasets.l3EquityFeed();
const strategy = Strategy.avellanedaStoikov({
  riskAversionGamma: 0.02,
  quoteLots: 40,
  maxInventoryLots: 250,
});
const risk = RiskPolicy.create({
  maxOrderLots: 15,
  maxPositionLots: 60,
  priceCollarWholeBps: 150,
  maxDrawdownCash: 25000.0,
  maxOtr: 20.0,
});

const base = feed.replay(strategy);
const guarded = feed.replay(strategy, risk);
console.log(
  `Unconstrained -> Fills: ${base.fillCount()}` +
    ` | End inv: ${base.finalInventoryLots()} lots` +
    ` | Net PnL: $${base.netPnlCash().toFixed(2)}`,
);
console.log(
  `Risk-guarded  -> Fills: ${guarded.fillCount()}` +
    ` | End inv: ${guarded.finalInventoryLots()} lots` +
    ` | Net PnL: $${guarded.netPnlCash().toFixed(2)}`,
);
