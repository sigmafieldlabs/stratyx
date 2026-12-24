from stratyx import Strategy, datasets

univ = datasets.multi_asset_universe()
candidates = [
    ("TSMOM 10d", Strategy.trend_carry(lookback_bars=10)),
    ("TSMOM 30d", Strategy.trend_carry(lookback_bars=30)),
    ("Kalman 1.9z", Strategy.kalman_pairs(entry_z=1.9)),
    ("PIT EPS L/S", Strategy.pit_factor("eps")),
]

holdout = univ.walk_forward(candidates, train_periods=520)
anchored = univ.walk_forward(
    candidates,
    train_periods=360,
    test_periods=130,
    anchored=True,
)
for tag, run in (("Holdout", holdout), ("Anchored", anchored)):
    print(
        f"{tag:<8} | is={run.mean_is_sharpe:.2f} "
        f"| oos={run.oos_sharpe:.2f} "
        f"| ret={run.sharpe_retention_ratio:.2f}"
    )
print(anchored)
anchored.show()
