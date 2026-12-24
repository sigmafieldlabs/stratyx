from stratyx import Strategy, datasets

univ = datasets.multi_asset_macro_futures_universe()
bt = univ.backtest(
    Strategy.trend_carry(
        lookback_bars=20,
        carry_weight=0.30,
        target_annual_vol=0.12,
    ),
    benchmark="equal_weight",
)
print(bt)
bt.show()
print(
    f"equity=${bt.final_equity:.2f} "
    f"| sharpe={bt.annualized_sharpe:.2f} "
    f"| max_dd={bt.max_drawdown_pct:.2f}%"
)
