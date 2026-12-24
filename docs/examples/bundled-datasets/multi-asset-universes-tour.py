import stratyx as sx

universes = [
    ("Equities + PIT", sx.datasets.multi_asset_universe()),
    ("Macro Futures", sx.datasets.multi_asset_macro_futures_universe()),
    ("Rates & Credit", sx.datasets.rates_credit_rv_universe()),
]
for label, univ in universes:
    syms = ", ".join(univ.symbols())
    bms = ", ".join(univ.benchmark_names()) or "none"
    print(
        f"{label}: {syms} | {univ.n_periods} periods | benchmarks: {bms}"
    )
