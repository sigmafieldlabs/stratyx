import stratyx as sx

universe = sx.datasets.multi_asset_universe()
strategy = sx.Strategy.pit_factor(
    "eps",
    quantile_fraction=0.25,
    gross_leverage=1.0,
)
run = universe.backtest(strategy, benchmark="SPY")

print(
    f"Sharpe: {run.annualized_sharpe:.2f}"
    f" | MaxDD: {run.max_drawdown_pct:.2f}%"
    f" | Costs: ${run.total_cost_cash:.0f}"
    f" | Final: ${run.final_equity:.0f}"
)
print(run, end="")
run.show()
