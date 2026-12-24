import {
  Execution,
  ExecutionModel,
  Resolution,
  Runner,
} from "stratyx";

class OfiDirectional {
  initialize(ctx) {
    ctx.setStartDate(2025, 1, 2);
    ctx.setEndDate(2025, 4, 30);
    ctx.setCash(250_000.0);
    ctx.setExecutionModel(
      ExecutionModel.portfolioMargin().feesBps(-0.2, 1.0),
    );
    this.sym = ctx.addEquity("AAPL", Resolution.Hour, "NASDAQ");
    this.ofi = ctx.ofi(this.sym, 16);
    this.vpin = ctx.vpin(this.sym, 20);
  }

  onData(ctx, data) {
    if (!(this.ofi.isReady && this.vpin.isReady)) return;
    if (this.vpin.value > 0.55) {
      ctx.liquidate(this.sym);
      return;
    }
    const bbo = data.bbo(this.sym);
    const skew = ((bbo.microprice - bbo.mid) / bbo.mid) * 10_000.0;
    if (this.ofi.value > 0.8 && skew > 0.02) {
      ctx.setHoldings(this.sym, 0.8, Execution.Twap);
    } else if (this.ofi.value < -0.8 && skew < -0.02) {
      ctx.setHoldings(this.sym, -0.8, Execution.Twap);
    }
  }
}

const run = Runner.backtest(new OfiDirectional());
console.log(run.text());
run.show();
const eq = run.finalEquity().toFixed(2);
const sr = run.sharpeRatio().toFixed(2);
console.log(`equity=$${eq} | sharpe=${sr}`);
