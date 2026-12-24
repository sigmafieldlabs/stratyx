import { Execution, ExecutionModel, Resolution, Runner } from "stratyx";

function runStyle(style) {
  let sym;
  let fast;
  let slow;
  return Runner.backtest(
    {
      initialize(ctx) {
        ctx.setStartDate(2024, 1, 1);
        ctx.setEndDate(2024, 12, 31);
        ctx.setCash(250000.0);
        ctx.setExecutionModel(
          ExecutionModel.crossMargin(2.0).feesBps(-0.3, 1.8),
        );
        sym = ctx.addEquity("NVDA", Resolution.Daily, "sim");
        fast = ctx.ema(sym, 6);
        slow = ctx.ema(sym, 18);
      },
      onData(ctx) {
        if (!slow.isReady) return;
        const w = fast.value > slow.value ? 0.6 : -0.3;
        ctx.setHoldings(sym, w, style);
      },
    },
    { name: "FeeCompare" },
  );
}

const maker = runStyle(Execution.PostOnlyPeg);
const taker = runStyle(Execution.Market);
for (const [label, run] of [
  ["PostOnlyPeg", maker],
  ["MarketSweep", taker],
]) {
  const res = JSON.parse(run.resultsJson());
  const fSign = (res.totalFeesCash >= 0 ? "+" : "") +
    res.totalFeesCash.toFixed(2);
  console.log(
    `${label} -> Fees: ${fSign}` +
      ` | Slippage: $${res.totalSlippageCash.toFixed(2)}` +
      ` | Final: $${run.finalEquity().toFixed(2)}`,
  );
}
maker.show();
