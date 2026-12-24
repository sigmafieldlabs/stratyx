from stratyx import (
    Covariance,
    Execution,
    Optimizer,
    Resolution,
    Runner,
    Strategy,
)


class ScreenedHrpUniverse(Strategy):
    def initialize(self, ctx):
        ctx.set_start_date(2024, 1, 2)
        ctx.set_end_date(2025, 12, 31)
        ctx.set_cash(1_000_000.0)
        ctx.add_universe(
            "US_EQUITIES",
            Resolution.Monthly,
            lambda coarse: [
                c.symbol
                for c in coarse
                if c.has_fundamentals and c.price > 100.0
            ],
            lambda fine: [
                f.symbol
                for f in fine
                if f.roe >= 0.25 and f.eps_growth_yoy >= 0.18
            ],
        )

    def on_data(self, ctx, data):
        if (
            not data.is_universe_rebalance_day
            or data.step_index < 21
        ):
            return
        targets = ctx.optimize_portfolio(
            data.active_universe,
            Optimizer.Hrp,
            Covariance.Denoised,
            42,
        )
        ctx.set_portfolio_targets(targets, Execution.Vwap)


run = Runner.backtest(ScreenedHrpUniverse())
print(run)
run.show()
print(
    f"final_equity=${run.final_equity:.2f} "
    f"| max_dd={run.max_drawdown_pct:.2f}%"
)
