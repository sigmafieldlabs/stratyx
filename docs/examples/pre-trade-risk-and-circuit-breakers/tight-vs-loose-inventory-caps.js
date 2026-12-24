import { RiskPolicy, Strategy, datasets } from "stratyx";

const feed = datasets.l3EquityFeed();
const maker = Strategy.avellanedaStoikov({
  riskAversionGamma: 0.03,
  intensityKappa: 1.2,
  volatilityTicks: 2.0,
  horizonSec: 30.0,
  quoteLots: 40,
  maxInventoryLots: 200,
  hysteresisTicks: 1,
});

const policies = [
  [
    "Loose Policy",
    RiskPolicy.create({
      maxOrderLots: 100,
      maxPositionLots: 250,
      priceCollarWholeBps: 150,
      maxDrawdownCash: 50000.0,
      maxOtr: 20.0,
    }),
  ],
  [
    "Tight Policy",
    RiskPolicy.create({
      maxOrderLots: 15,
      maxPositionLots: 30,
      priceCollarWholeBps: 100,
      maxDrawdownCash: 10000.0,
      maxOtr: 15.0,
    }),
  ],
];

const fmtSigned = (n) => (n >= 0 ? `+${n}` : `${n}`);
for (const [label, policy] of policies) {
  const run = feed.replay(maker, policy);
  const inv = run.inventoryArray();
  let peakInv = 0;
  for (const v of inv) peakInv = Math.max(peakInv, Math.abs(Math.trunc(v)));
  const orders = JSON.parse(run.resultsJson()).orders_submitted;
  const endInv = fmtSigned(run.finalInventoryLots()).padStart(4, " ");
  const pnl = run.netPnlCash();
  const pnlStr = (pnl >= 0 ? `+${pnl.toFixed(2)}` : pnl.toFixed(2));
  console.log(
    `${label.padEnd(12, " ")} ` +
      `orders=${String(orders).padStart(3, " ")} ` +
      `fills=${String(run.fillCount()).padStart(2, " ")} ` +
      `maker=${(run.makerFillRatio() * 100).toFixed(1).padStart(5, " ")}% ` +
      `peak_inv=${String(peakInv).padStart(3, " ")} ` +
      `end_inv=${endInv} pnl=$${pnlStr}`,
  );
  if (label === "Tight Policy") run.show();
  run.free();
}
feed.free();
