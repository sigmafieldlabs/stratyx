import stratyx as sx

feed = sx.datasets.l3_equity_feed()
runs = []
for gamma in (0.01, 0.05, 0.12):
    spec = sx.Strategy.avellaneda_stoikov(
        risk_aversion_gamma=gamma,
        quote_lots=25,
        max_inventory_lots=250,
        hysteresis_ticks=1,
    )
    run = feed.replay(spec)
    runs.append(run)
    print(
        f"gamma={gamma:.2f} -> Fills: {run.fill_count}"
        f" | Maker: {run.maker_fill_ratio * 100:.1f}%"
        f" | End inv: {run.final_inventory_lots} lots"
        f" | PnL: ${run.net_pnl_cash:.2f}"
    )

print(runs[1], end="")
runs[1].show()
