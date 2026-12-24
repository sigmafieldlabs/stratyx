import stratyx as sx


def run_style(style: sx.Execution) -> sx.ScriptBacktestRun:
    class FeeCompare(sx.Strategy):
        def initialize(self, ctx: sx.SetupContext) -> None:
            ctx.set_start_date(2024, 1, 1)
            ctx.set_end_date(2024, 12, 31)
            ctx.set_cash(250000.0)
            ctx.set_execution_model(
                sx.ExecutionModel.cross_margin(2.0).fees_bps(-0.30, 1.80)
            )
            self.sym = ctx.add_equity("NVDA", sx.Resolution.Daily, "sim")
            self.fast = ctx.ema(self.sym, 6)
            self.slow = ctx.ema(self.sym, 18)

        def on_data(self, ctx: sx.TradeContext, data: sx.DataSlice) -> None:
            if not self.slow.is_ready:
                return
            w = 0.6 if self.fast.value > self.slow.value else -0.3
            ctx.set_holdings(self.sym, w, style)

    return sx.Runner.backtest(FeeCompare(), name="FeeCompare")


maker = run_style(sx.Execution.PostOnlyPeg)
taker = run_style(sx.Execution.Market)
for label, run in [("PostOnlyPeg", maker), ("MarketSweep", taker)]:
    fees = run.results["totalFeesCash"]
    slip = run.results["totalSlippageCash"]
    print(
        f"{label} -> Fees: {fees:+.2f}"
        f" | Slippage: ${slip:.2f}"
        f" | Final: ${run.final_equity:.2f}"
    )
maker.show()
