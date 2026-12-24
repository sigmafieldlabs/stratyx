from stratyx import Strategy, datasets

univ = datasets.multi_asset_universe()
cmp = univ.compare(
    [
        ("TSMOM 5d", Strategy.trend_carry(lookback_bars=5)),
        ("TSMOM 15d", Strategy.trend_carry(lookback_bars=15)),
        ("TSMOM 40d", Strategy.trend_carry(lookback_bars=40)),
        ("Kalman 1.6z", Strategy.kalman_pairs(entry_z=1.6)),
        ("Kalman 2.1z", Strategy.kalman_pairs(entry_z=2.1)),
        ("PIT EPS L/S", Strategy.pit_factor("eps")),
    ]
)
print(cmp)
cmp.show()

for c in cmp.candidates:
    psr = c["probabilistic_sharpe_prob"] * 100.0
    dsr = c["deflated_sharpe_prob"] * 100.0
    print(
        f"{c['strategy_name']:<11} | sr={c['annualized_sharpe']:5.2f} "
        f"| psr={psr:5.1f}% | dsr={dsr:5.1f}%"
    )
