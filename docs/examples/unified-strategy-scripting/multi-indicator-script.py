from stratyx import (
    Execution,
    Resolution,
    Runner,
    Strategy,
)


class MultiIndicatorScript(Strategy):
    def initialize(self, ctx):
        ctx.set_start_date(2024, 1, 2)
        ctx.set_end_date(2025, 12, 31)
        ctx.set_cash(500_000.0)
        self.aapl = ctx.add_equity(
            "AAPL", Resolution.Daily, "NASDAQ"
        )
        self.msft = ctx.add_equity(
            "MSFT", Resolution.Daily, "NASDAQ"
        )
        self.ema = ctx.ema(self.aapl, 20)
        self.rsi = ctx.rsi(self.aapl, 14)
        self.boll = ctx.bollinger(self.aapl, 20, 2.0)
        self.kalman = ctx.kalman_spread(self.aapl, self.msft)

    def on_data(self, ctx, data):
        if not (self.boll.is_ready and self.kalman.is_ready):
            return
        px = data.close(self.aapl)
        trend = 0.25 if px > self.ema.value else -0.10
        if self.rsi.value > 72.0 or self.boll.percent_b > 0.95:
            trend = 0.0
        z = self.kalman.z_score
        pair_w = -0.30 if z > 1.2 else (0.30 if z < -1.2 else 0.0)
        ctx.set_holdings(
            self.aapl, trend + pair_w, Execution.AlmgrenChriss
        )
        ctx.set_holdings(
            self.msft, 0.25 - pair_w, Execution.AlmgrenChriss
        )


run = Runner.backtest(MultiIndicatorScript())
print(run)
run.show()
print(
    f"final_equity=${run.final_equity:.2f} "
    f"| sharpe={run.sharpe_ratio:.2f}"
)
