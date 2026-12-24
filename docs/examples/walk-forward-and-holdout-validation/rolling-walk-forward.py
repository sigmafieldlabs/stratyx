from stratyx import Strategy, datasets

univ = datasets.multi_asset_universe()
candidates = [
    ("TSMOM 10d", Strategy.trend_carry(lookback_bars=10)),
    ("TSMOM 30d", Strategy.trend_carry(lookback_bars=30)),
    ("Kalman 1.9z", Strategy.kalman_pairs(entry_z=1.9)),
    ("PIT EPS L/S", Strategy.pit_factor("eps")),
]

wf = univ.walk_forward(
    candidates, train_periods=252, test_periods=126
)
print(wf)
wf.show()
print(
    f"folds={len(wf.folds)} | mean_is={wf.mean_is_sharpe:.2f} "
    f"| oos={wf.oos_sharpe:.2f} "
    f"| retention={wf.sharpe_retention_ratio:.2f}"
)
