from stratyx import datasets

feed = datasets.l3_equity_feed()
spec = {
    "type": "ml_microstructure",
    "entry_threshold": 0.45,
    "ofi_weight": 0.65,
    "imbalance_weight": 0.35,
    "order_lots": 20,
}

run = feed.replay(spec)
print(run)
run.show()
print(
    f"fills={run.fill_count} "
    f"| maker_ratio={run.maker_fill_ratio * 100.0:.1f}% "
    f"| net_pnl=${run.net_pnl_cash:.2f}"
)
