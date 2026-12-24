from stratyx import ExecMethod, OrderMandate, datasets

feed = datasets.l3_equity_feed()
mandate = OrderMandate.buy(
    "AAPL",
    50_000.0,
    horizon_minutes=30.0,
    slices=10,
    arrival_price=185.0,
    volatility_per_min=0.14,
    temp_impact_eta=2.5e-5,
    perm_impact_gamma=4.0e-6,
)

cmp = feed.compare_execution(
    mandate,
    [ExecMethod.twap(), ExecMethod.vwap(1.4)],
)
print(cmp)
cmp.show()

for traj in cmp.trajectories:
    s = traj["child_trade_sizes"]
    print(
        f"{traj['label']:<12} | open={s[0]:7.1f} "
        f"mid={s[4]:7.1f} close={s[9]:7.1f}"
    )
