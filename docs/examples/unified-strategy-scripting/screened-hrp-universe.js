import {
  Covariance,
  Execution,
  Optimizer,
  Resolution,
  Runner,
} from "stratyx";

class ScreenedHrpUniverse {
  initialize(ctx) {
    ctx.setStartDate(2024, 1, 2);
    ctx.setEndDate(2025, 12, 31);
    ctx.setCash(1_000_000.0);
    ctx.addUniverse(
      "US_EQUITIES",
      Resolution.Monthly,
      (coarse) =>
        coarse
          .filter((c) => c.hasFundamentals && c.price > 100.0)
          .map((c) => c.symbol),
      (fine) =>
        fine
          .filter((f) => f.roe >= 0.25 && f.epsGrowthYoy >= 0.18)
          .map((f) => f.symbol),
    );
  }

  onData(ctx, data) {
    if (!data.isUniverseRebalanceDay || data.stepIndex < 21) return;
    const targets = ctx.optimizePortfolio(
      data.activeUniverse,
      Optimizer.Hrp,
      Covariance.Denoised,
      42,
    );
    ctx.setPortfolioTargets(targets, Execution.Vwap);
  }
}

const run = Runner.backtest(new ScreenedHrpUniverse());
console.log(run.text());
run.show();
const eq = run.finalEquity().toFixed(2);
const dd = run.maxDrawdownPct().toFixed(2);
console.log(`final_equity=$${eq} | max_dd=${dd}%`);
