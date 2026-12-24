import { simulateConcentratedAmm } from "stratyx";

const swaps = [18.0, -55000.0, 22.0, -68000.0, -45000.0, 16.0, -52000.0, 19.0];
const sim = simulateConcentratedAmm({
  initialSpot: 3500.0,
  feeWholeBps: 5,
  priceLower: 3250.0,
  priceUpper: 3750.0,
  liquidity: 250000.0,
  hedgeBandToken0: 0.5,
  signedSwaps: swaps,
});

const net =
  (sim.net_fee_minus_lvr_quote >= 0 ? "+" : "") +
  sim.net_fee_minus_lvr_quote.toFixed(2);
console.log(
  `Spot: $${sim.initial_spot.toFixed(2)} -> $${sim.final_spot.toFixed(2)}` +
    ` | Ticks crossed: ${sim.ticks_crossed}`,
);
console.log(
  `LP fees: $${sim.lp_fees_earned_quote.toFixed(2)}` +
    ` | LVR: $${sim.cumulative_lvr_quote.toFixed(2)} | Net: ${net}`,
);
console.log(
  `Final LP delta: ${sim.final_lp_delta.toFixed(3)} ETH` +
    ` | CEX hedges: ${sim.hedge_trade_count}`,
);
