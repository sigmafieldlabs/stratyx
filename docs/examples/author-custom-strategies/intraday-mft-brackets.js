import { runMftBarsBacktest } from "stratyx";

const barsCsv = [
  "symbol,open_ns,close_ns,open,high,low,close,volume",
  "AAPL,1700000000000000000,1700000300000000000," +
    "185.00,185.40,184.80,185.10,50000",
  "NVDA,1700000000000000000,1700000300000000000," +
    "120.00,120.50,119.70,120.10,80000",
  "AAPL,1700000300000000000,1700000600000000000," +
    "185.15,187.40,185.05,187.10,62000",
  "NVDA,1700000300000000000,1700000600000000000," +
    "120.05,120.20,117.80,118.10,95000",
  "AAPL,1700000600000000000,1700000900000000000," +
    "187.10,187.60,186.90,187.40,54000",
  "NVDA,1700000600000000000,1700000900000000000," +
    "118.10,118.60,117.90,118.40,70000",
].join("\n");

const entered = new Set();
const res = runMftBarsBacktest(
  barsCsv,
  (ctx, bar) => {
    if (!entered.has(bar.symbol)) {
      entered.add(bar.symbol);
      const tp = bar.close * 1.01;
      const sl = bar.close * 0.985;
      ctx.submitBracket(bar.symbol, "Buy", tp, sl, 100);
    }
  },
  { initialCash: 100_000.0 },
);

const eq = res.net_equity_curve.at(-1).toFixed(2);
const fees = res.total_fees_cash.toFixed(2);
const pos = res.final_positions_lots;
console.log(
  `fills=${res.fills.length} | end_equity=$${eq} | fees=$${fees}`,
);
const aapl = pos.AAPL ?? 0;
const nvda = pos.NVDA ?? 0;
console.log(`final_lots: AAPL=${aapl} NVDA=${nvda}`);
