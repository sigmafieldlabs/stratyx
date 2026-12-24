from stratyx import calibrate_svi_smile, datasets

universe = datasets.multi_asset_universe()
growth_w = [0.22, 0.20, 0.14, 0.22, 0.22]
defensive_w = [0.18, 0.12, 0.34, 0.26, 0.10]
weights = [
    growth_w if (t // 63) % 2 == 0 else defensive_w
    for t in range(universe.n_periods)
]

bt = universe.backtest_weights(
    "External CVaR Targets",
    weights,
    benchmark="SPY",
)
bt.show()
print(
    f"Target-Weight Bridge: equity=${bt.final_equity:.2f} "
    f"sharpe={bt.annualized_sharpe:.2f} "
    f"max_dd={bt.max_drawdown_pct:.2f}% "
    f"cost=${bt.total_cost_cash:.2f}"
)

quotes = [
    (17000.0, 0.268),
    (17750.0, 0.236),
    (18500.0, 0.212),
    (19250.0, 0.201),
    (20000.0, 0.198),
]
strikes = [17500.0, 18500.0, 19500.0]
vols = calibrate_svi_smile(18500.0, 0.25, quotes, strikes)
print(
    "SVI Vol-Surface Bridge: "
    + " ".join(
        f"K=${k / 100:.0f}->IV={iv * 100:.2f}%"
        for k, iv in zip(strikes, vols)
    )
)
