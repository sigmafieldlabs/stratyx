from stratyx import ExecMethod, OrderMandate, datasets

feed = datasets.l3_equity_feed()
mandate = OrderMandate.sell(
    "AAPL",
    40_000.0,
    horizon_minutes=40.0,
    slices=8,
    arrival_price=185.0,
    volatility_per_min=0.15,
    temp_impact_eta=3.0e-5,
    perm_impact_gamma=5.0e-6,
)

cmp = feed.compare_execution(
    mandate,
    [
        ExecMethod.twap(),
        ExecMethod.pov(0.12),
        ExecMethod.vwap(1.4),
    ],
)
print(cmp)
cmp.show()

for traj in cmp.trajectories:
    rem_mid = traj["remaining_inventory"][4]
    print(
        f"{traj['label']:<12} | mid_rem={rem_mid:8.1f} "
        f"is={traj['expected_shortfall_bps']:.2f} bps"
    )
