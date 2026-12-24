from stratyx import (
    Execution,
    ExecutionModel,
    Resolution,
    Runner,
    Strategy,
)


class OfiDirectional(Strategy):
    def initialize(self, ctx):
        ctx.set_start_date(2025, 1, 2)
        ctx.set_end_date(2025, 4, 30)
        ctx.set_cash(250_000.0)
        ctx.set_execution_model(
            ExecutionModel.portfolio_margin().fees_bps(-0.2, 1.0)
        )
        self.sym = ctx.add_equity("AAPL", Resolution.Hour, "NASDAQ")
        self.ofi = ctx.ofi(self.sym, 16)
        self.vpin = ctx.vpin(self.sym, 20)

    def on_data(self, ctx, data):
        if not (self.ofi.is_ready and self.vpin.is_ready):
            return
        if self.vpin.value > 0.55:
            ctx.liquidate(self.sym)
            return
        bbo = data.bbo(self.sym)
        skew = ((bbo.microprice - bbo.mid) / bbo.mid) * 10_000.0
        if self.ofi.value > 0.8 and skew > 0.02:
            ctx.set_holdings(self.sym, 0.80, Execution.Twap)
        elif self.ofi.value < -0.8 and skew < -0.02:
            ctx.set_holdings(self.sym, -0.80, Execution.Twap)


run = Runner.backtest(OfiDirectional())
print(run)
run.show()
print(
    f"equity=${run.final_equity:.2f} "
    f"| sharpe={run.sharpe_ratio:.2f}"
)
