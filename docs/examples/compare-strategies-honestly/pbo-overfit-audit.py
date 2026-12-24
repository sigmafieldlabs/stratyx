from stratyx import Strategy, datasets

univ = datasets.rates_credit_rv_universe()
grid = [
    (f"Sweep {lb}d", Strategy.trend_carry(lookback_bars=lb))
    for lb in (3, 5, 8, 12, 18, 25)
]

cmp = univ.compare(grid)
print(cmp)
cmp.show()

cscv = cmp.cscv
print(
    f"pbo={cscv['pbo'] * 100.0:.1f}% "
    f"| oos_rank={cscv['mean_oos_relative_rank']:.3f} "
    f"| splits={cscv['combinations_evaluated']}"
)
