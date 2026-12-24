import { Execution, Resolution, Runner } from "stratyx";

class MultiIndicatorScript {
  initialize(ctx) {
    ctx.setStartDate(2024, 1, 2);
    ctx.setEndDate(2025, 12, 31);
    ctx.setCash(500_000.0);
    this.aapl = ctx.addEquity("AAPL", Resolution.Daily, "NASDAQ");
    this.msft = ctx.addEquity("MSFT", Resolution.Daily, "NASDAQ");
    this.ema = ctx.ema(this.aapl, 20);
    this.rsi = ctx.rsi(this.aapl, 14);
    this.boll = ctx.bollinger(this.aapl, 20, 2.0);
    this.kalman = ctx.kalmanSpread(this.aapl, this.msft);
  }

  onData(ctx, data) {
    if (!(this.boll.isReady && this.kalman.isReady)) return;
    const px = data.close(this.aapl);
    let trend = px > this.ema.value ? 0.25 : -0.1;
    if (this.rsi.value > 72.0 || this.boll.percentB > 0.95) {
      trend = 0.0;
    }
    const z = this.kalman.zScore;
    const pairW = z > 1.2 ? -0.3 : z < -1.2 ? 0.3 : 0.0;
    ctx.setHoldings(
      this.aapl,
      trend + pairW,
      Execution.AlmgrenChriss,
    );
    ctx.setHoldings(
      this.msft,
      0.25 - pairW,
      Execution.AlmgrenChriss,
    );
  }
}

const run = Runner.backtest(new MultiIndicatorScript());
console.log(run.text());
run.show();
const eq = run.finalEquity().toFixed(2);
const sr = run.sharpeRatio().toFixed(2);
console.log(`final_equity=$${eq} | sharpe=${sr}`);
