import stratyx as sx

feed = sx.datasets.l3_equity_feed()
runs = []
for h_ticks in (1, 2, 4):
    spec = sx.Strategy.avellaneda_stoikov(
        risk_aversion_gamma=0.05,
        volatility_ticks=1.2,
        quote_lots=25,
        hysteresis_ticks=h_ticks,
    )
    run = feed.replay(spec)
    runs.append(run)
    orders = run.results["orders_submitted"]
    print(
        f"hysteresis={h_ticks}t -> Orders: {orders}"
        f" | Fills: {run.fill_count}"
        f" | End inv: {run.final_inventory_lots} lots"
        f" | PnL: ${run.net_pnl_cash:.2f}"
    )

runs[1].show()
