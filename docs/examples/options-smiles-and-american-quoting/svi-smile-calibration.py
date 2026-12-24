import stratyx as sx

quotes = [
    (17000.0, 0.295),
    (17750.0, 0.260),
    (18500.0, 0.235),
    (19250.0, 0.224),
    (20000.0, 0.228),
]
strikes = [k for k, _ in quotes]
fitted = sx.calibrate_svi_smile(18500.0, 1.0, quotes, strikes)

for (k_ticks, obs_iv), fit_iv in zip(quotes, fitted):
    strike_usd = k_ticks / 100.0
    err_bps = (fit_iv - obs_iv) * 10000.0
    print(
        f"Strike ${strike_usd:.2f}: market {obs_iv * 100:.2f}%"
        f" | SVI {fit_iv * 100:.2f}% | diff {err_bps:+.1f} bps"
    )
