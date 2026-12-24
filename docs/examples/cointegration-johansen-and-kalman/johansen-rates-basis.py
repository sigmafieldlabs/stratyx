from stratyx import Strategy, datasets, fit_johansen

univ = datasets.rates_credit_rv_universe()
raw = univ.close_prices()
flat = (
    raw.ravel().tolist()
    if hasattr(raw, "ravel")
    else list(raw)
)
n_rows = univ.n_periods + 1
sub = [
    flat[r * 5 + c]
    for r in range(n_rows)
    for c in (1, 2, 3, 4)
]

joh = fit_johansen(n_rows, 4, sub, ar_diff_lags=1)
w = joh["dominant_weights"]
print(
    f"rank_95={joh['cointegrating_rank_95']} "
    f"| trace0={joh['trace_stats'][0]:.2f} "
    f"(crit95={joh['trace_crit_95'][0]:.2f})"
)
print(
    f"weights: UST10Y={w[0]:.3f} SOFR10Y={w[1]:.3f} "
    f"CDXIG={w[2]:.3f} IGCORP={w[3]:.3f}"
)

bt = univ.backtest(
    Strategy.johansen_basket(
        lookback_bars=60,
        entry_z=2.2,
        exit_z=0.4,
        gross_leverage=1.0,
    ),
    benchmark="equal_weight",
)
print(bt)
bt.show()
