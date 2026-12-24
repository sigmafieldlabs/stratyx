from stratyx import Strategy, datasets

univ = datasets.rates_credit_rv_universe()
bt = univ.backtest(
    Strategy.johansen_basket(
        lookback_bars=45,
        entry_z=1.8,
        exit_z=0.35,
        gross_leverage=1.2,
    ),
    benchmark="equal_weight",
)
print(bt)
bt.show()
print(
    f"assets={len(univ.symbols())} | periods={univ.n_periods} "
    f"| costs=${bt.total_cost_cash:.2f}"
)
