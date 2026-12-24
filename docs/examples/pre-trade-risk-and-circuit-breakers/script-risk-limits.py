from stratyx import (
    Execution,
    ExecutionModel,
    Resolution,
    RiskLimits,
    Runner,
    Strategy,
)


class CappedTrend(Strategy):
    def __init__(self, max_pct: float, max_ord: int, max_pos: int) -> None:
        self.limits = RiskLimits(
            max_position_pct=max_pct,
            max_order_lots=max_ord,
            max_position_lots=max_pos,
            max_drawdown_pct=8.0,
            price_collar_bps=150.0,
        )

    def initialize(self, ctx) -> None:
        ctx.set_start_date(2024, 1, 1)
        ctx.set_end_date(2024, 12, 31)
        ctx.set_cash(200000.0)
        ctx.set_execution_model(
            ExecutionModel.cross_margin(3.0).fees_bps(-0.2, 1.0).latency_us(50)
        )
        ctx.set_risk_limits(self.limits)
        self.nvda = ctx.add_equity("NVDA", Resolution.Daily, "nyse")
        self.fast = ctx.ema(self.nvda, 8)
        self.slow = ctx.ema(self.nvda, 21)

    def on_data(self, ctx, _data) -> None:
        if not self.slow.is_ready:
            return
        if self.fast.value > self.slow.value:
            ctx.set_holdings(self.nvda, 0.90, Execution.AlmgrenChriss)
        else:
            ctx.liquidate(self.nvda)


for label, pct, ord_cap, pos_cap in [
    ("Unconstrained", 1.00, 5000, 25000),
    ("Capped (25%)", 0.25, 150, 600),
]:
    strat = CappedTrend(pct, ord_cap, pos_cap)
    run = Runner.backtest(strat, name="CappedTrend")
    print(
        f"{label:<13} final=${run.final_equity:9.2f} "
        f"ret={run.total_return_pct:+6.2f}% "
        f"sharpe={run.sharpe_ratio:4.2f} "
        f"max_dd={run.max_drawdown_pct:4.2f}%"
    )
    if label == "Capped (25%)":
        run.show()
