import { simulateConcentratedAmm } from "stratyx";

const swaps = [90.0, -290000.0, 120.0, 110.0, -360000.0, 85.0];
const ranges = [
  ["Narrow [3460, 3540]", 3460.0, 3540.0, 320000.0],
  ["Medium [3250, 3750]", 3250.0, 3750.0, 200000.0],
  ["Wide   [2900, 4100]", 2900.0, 4100.0, 130000.0],
];

for (const [label, lo, hi, liq] of ranges) {
  const s = simulateConcentratedAmm({
    initialSpot: 3500.0,
    feeWholeBps: 5,
    priceLower: lo,
    priceUpper: hi,
    liquidity: liq,
    hedgeBandToken0: 0.5,
    signedSwaps: swaps,
  });
  const net =
    (s.net_fee_minus_lvr_quote >= 0 ? "+" : "") +
    s.net_fee_minus_lvr_quote.toFixed(2);
  console.log(
    `${label} -> Fees: $${s.lp_fees_earned_quote.toFixed(2)}` +
      ` | LVR: $${s.cumulative_lvr_quote.toFixed(2)}` +
      ` | Net: ${net}` +
      ` | Hedges: ${s.hedge_trade_count}` +
      ` | Ticks: ${s.ticks_crossed}`,
  );
}
