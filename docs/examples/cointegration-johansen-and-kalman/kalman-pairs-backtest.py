from stratyx import Strategy, datasets

univ = datasets.multi_asset_universe()
bt = univ.backtest(
    Strategy.kalman_pairs(
        entry_z=1.9,
        exit_z=0.4,
        stop_z=4.2,
        gross_leverage=0.8,
    ),
    benchmark="SPY",
)
print(bt)
bt.show()
print(
    f"sharpe={bt.annualized_sharpe:.2f} "
    f"| psr={bt.probabilistic_sharpe_prob * 100.0:.1f}% "
    f"| costs=${bt.total_cost_cash:.2f}"
)
