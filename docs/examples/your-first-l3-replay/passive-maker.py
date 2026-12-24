import stratyx as sx

feed = sx.datasets.l3_equity_feed()
strategy = sx.Strategy.avellaneda_stoikov(
    risk_aversion_gamma=0.05,
    quote_lots=25,
    max_inventory_lots=250,
    hysteresis_ticks=1,
)
run = feed.replay(strategy)

print(
    f"Net PnL: ${run.net_pnl_cash:.2f} | Fills: {run.fill_count}"
    f" | Maker: {run.maker_fill_ratio * 100:.1f}%"
    f" | End inv: {run.final_inventory_lots} lots"
)
print(run, end="")
run.show()
