import { datasets } from "stratyx";

const univ = datasets.multiAssetUniverse();

function pitValueMomentum(ctx) {
  const n = ctx.nAssets;
  const t = ctx.periodIndex;
  if (t < 20) return new Array(n).fill(1.0 / n);
  const scores = [];
  for (let i = 0; i < n; i += 1) {
    const sym = ctx.symbols[i];
    const px = ctx.closePrices[i];
    const prev = ctx.priceHistory[(t - 20) * n + i];
    const mom = (px - prev) / prev;
    const eps = ctx.fundamental(sym, "eps") ?? 1.5;
    scores.push(Math.max(0.05, eps * (1.0 + 2.0 * mom)));
  }
  const tot = scores.reduce((a, b) => a + b, 0.0);
  return scores.map((s) => s / tot);
}

const bt = univ.backtestCustom(
  "CausalPitMomentum",
  pitValueMomentum,
  { benchmark: "SPY" },
);
console.log(bt.text());
bt.show();
const sr = bt.annualizedSharpe().toFixed(2);
const eq = bt.finalEquity().toFixed(2);
console.log(`sharpe=${sr} | final_equity=$${eq}`);
