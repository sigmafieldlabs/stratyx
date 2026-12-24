from array import array
from stratyx import almgren_chriss_schedule, datasets

universe = datasets.multi_asset_universe()
n_assets = len(universe.symbols())
n_periods = universe.n_periods

closes_buf = universe.close_prices()
returns_buf = universe.period_returns()
mv = memoryview(returns_buf)
print(
    f"PEP-3118 returns: format={mv.format} itemsize={mv.itemsize}B "
    f"len={len(returns_buf)} bytes={mv.nbytes}"
)

flat_closes = memoryview(closes_buf).cast("B").cast("d")
first_row = [round(flat_closes[a], 2) for a in range(n_assets)]
print(f"Day-0 closes ({', '.join(universe.symbols())}): {first_row}")

weights_buf = array("d", [0.0] * (n_periods * n_assets))
for t in range(n_periods):
    for a in range(n_assets):
        weights_buf[t * n_assets + a] = 1.0 / n_assets

bt = universe.backtest_weights(
    "PEP-3118 Equal-Weight Buffer",
    weights_buf,
    benchmark="SPY",
)
bt.show()
eq_mv = memoryview(bt.equity_curve).cast("B").cast("d")
ac_raw = almgren_chriss_schedule(50000.0, 30.0, 5, 0.12, 2.5e-5, 1e-6)
ac_mv = memoryview(ac_raw).cast("B").cast("d")
print(
    f"Backtest equity={eq_mv[-1]:.2f} sharpe={bt.annualized_sharpe:.2f} | "
    f"AC slices={[round(v, 0) for v in ac_mv]}"
)
