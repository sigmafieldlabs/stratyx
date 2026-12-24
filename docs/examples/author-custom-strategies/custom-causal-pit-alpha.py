from stratyx import datasets

univ = datasets.multi_asset_universe()


def pit_value_momentum(ctx):
    n = ctx.n_assets
    t = ctx.period_index
    if t < 20 or t % 21 != 0:
        if t < 20:
            return [1.0 / n] * n
    hist = (
        ctx.price_history.ravel()
        if hasattr(ctx.price_history, "ravel")
        else ctx.price_history
    )
    scores = []
    for i, sym in enumerate(ctx.symbols):
        px = float(ctx.close_prices[i])
        prev = float(hist[(t - 20) * n + i])
        mom = (px - prev) / prev
        eps = ctx.fundamental(sym, "eps") or 1.5
        scores.append(max(0.05, eps * (1.0 + 2.0 * mom)))
    tot = sum(scores)
    return [s / tot for s in scores]


bt = univ.backtest_custom(
    "CausalPitMomentum", pit_value_momentum, benchmark="SPY"
)
print(bt)
bt.show()
print(
    f"sharpe={bt.annualized_sharpe:.2f} "
    f"| final_equity=${bt.final_equity:.2f}"
)
