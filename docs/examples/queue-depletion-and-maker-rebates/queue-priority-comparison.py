import stratyx as sx


def run_queue(model: sx.QueueModel) -> sx.ScriptBacktestRun:
    class QueueQuoter(sx.Strategy):
        def initialize(self, ctx: sx.SetupContext) -> None:
            ctx.set_start_date(2024, 1, 1)
            ctx.set_end_date(2024, 6, 30)
            ctx.set_cash(250000.0)
            ctx.set_execution_model(
                sx.ExecutionModel.cross_margin(3.0)
                .fees_bps(-0.25, 1.5)
                .queue_model(model)
            )
            self.sym = ctx.add_equity("AAPL", sx.Resolution.Daily, "sim")

        def on_data(self, ctx: sx.TradeContext, data: sx.DataSlice) -> None:
            bbo = data.bbo(self.sym)
            ctx.quote_two_sided(self.sym, bbo.bid, bbo.ask, 25, True)

    return sx.Runner.backtest(QueueQuoter(), name="QueueQuoter")


fifo = run_queue(sx.QueueModel.ExactL3Fifo)
tail = run_queue(sx.QueueModel.PessimisticTail)
for label, run in [("ExactL3Fifo", fifo), ("PessimisticTail", tail)]:
    fills = len(run.results["fills"])
    rebate = -run.results["totalFeesCash"]
    print(
        f"{label}: {fills} fills"
        f" | Rebates: ${rebate:.2f}"
        f" | Final: ${run.final_equity:.2f}"
    )
