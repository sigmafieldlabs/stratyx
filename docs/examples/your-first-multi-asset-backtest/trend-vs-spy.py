import stratyx as sx

universe = sx.datasets.multi_asset_universe()
strategy = sx.Strategy.trend_carry(
    lookback_bars=40,
    carry_weight=0.25,
    target_annual_vol=0.12,
)
run = universe.backtest(strategy, benchmark="SPY")

print(
    f"Sharpe: {run.annualized_sharpe:.2f}"
    f" | PSR: {run.probabilistic_sharpe_prob * 100:.1f}%"
    f" | MaxDD: {run.max_drawdown_pct:.2f}%"
    f" | Final: ${run.final_equity:.0f}"
)
print(run, end="")
run.show()
