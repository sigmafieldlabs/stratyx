import stratyx as sx

perp_feed = sx.datasets.l3_crypto_perp_feed()
spec = sx.Strategy.glft(
    gamma=0.6,
    sigma_ticks=0.8,
    intensity_a=2.0,
    kappa=1.2,
    quote_lots=15,
    max_inventory_lots=60,
)
run = perp_feed.replay(spec)

print(
    f"{perp_feed.symbol} GLFT -> Fills: {run.fill_count}"
    f" | Maker: {run.maker_fill_ratio * 100:.1f}%"
    f" | End inv: {run.final_inventory_lots} lots"
    f" | PnL: ${run.net_pnl_cash:.2f}"
)
print(run, end="")
run.show()
