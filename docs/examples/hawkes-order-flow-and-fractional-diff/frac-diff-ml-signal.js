import {
  Execution,
  MlModelSpec,
  Resolution,
  Runner,
} from "stratyx";

class FracDiffSignal {
  initialize(ctx) {
    ctx.setStartDate(2025, 1, 2);
    ctx.setEndDate(2025, 4, 30);
    ctx.setCash(250_000.0);
    this.sym = ctx.addEquity("NVDA", Resolution.Hour, "NASDAQ");
    this.vol = ctx.rollingVol(this.sym, 20);
    this.ml = ctx.addMlModel(
      this.sym,
      MlModelSpec.walkForwardRidgeGbdt(
        ["frac_diff_close", "ofi_zscore"],
        {
          targetHorizonBars: 4,
          trainWindowBars: 60,
          retrainEveryBars: 15,
          purgeEmbargoBars: 4,
        },
      ),
    );
  }

  onData(ctx, data) {
    if (!(this.ml.isReady && this.vol.isReady)) return;
    const pred = this.ml.predictBps(data);
    const cost = ctx.estimatedRoundTripCostBps(this.sym);
    const scale = Math.min(0.85, 0.2 / Math.max(this.vol.value, 0.1));
    if (pred > 1.5 * cost) {
      ctx.setHoldings(this.sym, scale, Execution.AlmgrenChriss);
    } else if (pred < -1.5 * cost) {
      ctx.setHoldings(this.sym, -scale, Execution.AlmgrenChriss);
    }
  }
}

const run = Runner.backtest(new FracDiffSignal());
console.log(run.text());
run.show();
const ret = run.totalReturnPct().toFixed(2);
const sr = run.sharpeRatio().toFixed(2);
console.log(`return=${ret}% | sharpe=${sr}`);
