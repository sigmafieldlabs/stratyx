import {
  Execution,
  ExecutionModel,
  Resolution,
  RiskLimits,
  Runner,
} from "stratyx";

class CappedTrend {
  constructor(maxPct, maxOrd, maxPos) {
    this.limits = new RiskLimits({
      maxPositionPct: maxPct,
      maxOrderLots: maxOrd,
      maxPositionLots: maxPos,
      maxDrawdownPct: 8.0,
      priceCollarBps: 150.0,
    });
  }

  initialize(ctx) {
    ctx.setStartDate(2024, 1, 1);
    ctx.setEndDate(2024, 12, 31);
    ctx.setCash(200000.0);
    ctx.setExecutionModel(
      ExecutionModel.crossMargin(3.0).feesBps(-0.2, 1.0).setLatencyUs(50),
    );
    ctx.setRiskLimits(this.limits);
    this.nvda = ctx.addEquity("NVDA", Resolution.Daily, "nyse");
    this.fast = ctx.ema(this.nvda, 8);
    this.slow = ctx.ema(this.nvda, 21);
  }

  onData(ctx, _data) {
    if (!this.slow.isReady) return;
    if (this.fast.value > this.slow.value) {
      ctx.setHoldings(this.nvda, 0.90, Execution.AlmgrenChriss);
    } else {
      ctx.liquidate(this.nvda);
    }
  }
}

for (const [label, pct, ordCap, posCap] of [
  ["Unconstrained", 1.00, 5000, 25000],
  ["Capped (25%)", 0.25, 150, 600],
]) {
  const run = Runner.backtest(new CappedTrend(pct, ordCap, posCap), {
    name: "CappedTrend",
  });
  const ret = run.totalReturnPct();
  const retStr = (ret >= 0 ? `+${ret.toFixed(2)}` : ret.toFixed(2)).padStart(
    6,
    " ",
  );
  console.log(
    `${label.padEnd(13, " ")} ` +
      `final=$${run.finalEquity().toFixed(2).padStart(9, " ")} ` +
      `ret=${retStr}% ` +
      `sharpe=${run.sharpeRatio().toFixed(2).padStart(4, " ")} ` +
      `max_dd=${run.maxDrawdownPct().toFixed(2).padStart(4, " ")}%`,
  );
  if (label === "Capped (25%)") run.show();
  run.free();
}
