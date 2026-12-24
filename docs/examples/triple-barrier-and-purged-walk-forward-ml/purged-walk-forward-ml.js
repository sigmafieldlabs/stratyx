import {
  Execution,
  MlModelSpec,
  Resolution,
  Runner,
} from "stratyx";

class PurgedMicroMl {
  initialize(ctx) {
    ctx.setStartDate(2025, 1, 2);
    ctx.setEndDate(2025, 5, 30);
    ctx.setCash(250_000.0);
    this.sym = ctx.addEquity("AAPL", Resolution.Hour, "NASDAQ");
    this.ml = ctx.addMlModel(
      this.sym,
      MlModelSpec.walkForwardRidgeGbdt(
        [
          "ofi_zscore",
          "vpin_50",
          "microprice_skew_bps",
          "frac_diff_close",
        ],
        {
          targetHorizonBars: 6,
          trainWindowBars: 80,
          retrainEveryBars: 20,
          purgeEmbargoBars: 8,
        },
      ),
    );
  }

  onData(ctx, data) {
    if (!this.ml.isReady || this.ml.confidence < 0.6) return;
    const pred = this.ml.predictBps(data);
    const cost = ctx.estimatedRoundTripCostBps(this.sym);
    if (pred > 1.25 * cost) {
      ctx.setHoldings(this.sym, 0.75, Execution.AlmgrenChriss);
    } else if (pred < -1.25 * cost) {
      ctx.setHoldings(this.sym, -0.75, Execution.AlmgrenChriss);
    }
  }
}

const run = Runner.backtest(new PurgedMicroMl());
console.log(run.text());
run.show();
const eq = run.finalEquity().toFixed(2);
const dd = run.maxDrawdownPct().toFixed(2);
console.log(`final_equity=$${eq} | max_dd=${dd}%`);
