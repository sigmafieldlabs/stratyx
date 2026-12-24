import stratyx
from stratyx import Strategy, datasets, portfolio_risk_metrics

universe = datasets.multi_asset_universe()
strategy = Strategy.kalman_pairs(
    entry_z=1.75,
    exit_z=0.35,
    stop_z=4.0,
    gross_leverage=1.0,
)
bt = universe.backtest(strategy, benchmark="SPY")
bt.show()

m = portfolio_risk_metrics(
    bt.net_returns,
    periods_per_year=252.0,
    risk_free_per_period=0.0,
)
print(
    f"CAGR={m['annualized_return'] * 100:.2f}% "
    f"Vol={m['annualized_volatility'] * 100:.2f}% "
    f"MaxDD={m['max_drawdown_pct']:.2f}%"
)
print(
    f"Sharpe={m['sharpe_ratio']:.2f} "
    f"Sortino={m['sortino_ratio']:.2f} "
    f"Calmar={m['calmar_ratio']:.2f} "
    f"Omega={m['omega_ratio']:.2f} "
    f"ProfitFactor={m['profit_factor']:.2f}"
)
print(
    f"WinRate={m['win_rate'] * 100:.1f}% "
    f"Skew={m['skewness']:.3f} "
    f"ExKurt={m['excess_kurtosis']:.3f} "
    f"TailRatio={m['tail_ratio']:.2f}"
)
print(
    f"Hist95: VaR={m['historical_var_95'] * 100:.2f}% "
    f"CVaR={m['historical_cvar_95'] * 100:.2f}%"
)
print(
    f"Tail99: VaR={m['historical_var_99'] * 100:.2f}% "
    f"CVaR={m['historical_cvar_99'] * 100:.2f}% "
    f"CF-VaR={m['cornish_fisher_var_99'] * 100:.2f}%"
)
