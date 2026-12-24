from stratyx import Strategy, datasets, portfolio_risk_metrics

universe = datasets.multi_asset_universe()
candidates = [
    (
        "Kalman Pairs",
        Strategy.kalman_pairs(
            entry_z=1.75, exit_z=0.35, stop_z=4.0, gross_leverage=1.0
        ),
    ),
    (
        "TSMOM + Carry",
        Strategy.trend_carry(
            lookback_bars=5, carry_weight=0.25, target_annual_vol=0.12
        ),
    ),
    (
        "PIT EPS Factor",
        Strategy.pit_factor(
            "eps", quantile_fraction=0.25, gross_leverage=1.0
        ),
    ),
]

for label, spec in candidates:
    bt = universe.backtest(spec)
    m = portfolio_risk_metrics(bt.net_returns, periods_per_year=252.0)
    print(
        f"{label:<14} Sortino={m['sortino_ratio']:5.2f} "
        f"Calmar={m['calmar_ratio']:5.2f} Omega={m['omega_ratio']:4.2f} "
        f"CVaR99={m['historical_cvar_99'] * 100:4.2f}% "
        f"CF99={m['cornish_fisher_var_99'] * 100:4.2f}% "
        f"DD={m['max_drawdown_pct']:5.2f}%"
    )
