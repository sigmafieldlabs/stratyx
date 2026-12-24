from stratyx import RiskPolicy, Strategy, datasets

feed = datasets.l3_equity_feed()
maker = Strategy.avellaneda_stoikov(
    risk_aversion_gamma=0.03,
    intensity_kappa=1.2,
    volatility_ticks=2.0,
    horizon_sec=30.0,
    quote_lots=40,
    max_inventory_lots=200,
    hysteresis_ticks=1,
)

policies = [
    (
        "Loose Policy",
        RiskPolicy.create(
            max_order_lots=100,
            max_position_lots=250,
            price_collar_whole_bps=150,
            max_drawdown_cash=50000.0,
            max_otr=20.0,
        ),
    ),
    (
        "Tight Policy",
        RiskPolicy.create(
            max_order_lots=15,
            max_position_lots=30,
            price_collar_whole_bps=100,
            max_drawdown_cash=10000.0,
            max_otr=15.0,
        ),
    ),
]

for label, policy in policies:
    run = feed.replay(maker, policy)
    peak_inv = int(max(abs(v) for v in run.inventories))
    orders = run.results["orders_submitted"]
    print(
        f"{label:<12} orders={orders:3d} fills={run.fill_count:2d} "
        f"maker={run.maker_fill_ratio * 100:5.1f}% peak_inv={peak_inv:3d} "
        f"end_inv={run.final_inventory_lots:+4d} pnl=${run.net_pnl_cash:+.2f}"
    )
    if label == "Tight Policy":
        run.show()
