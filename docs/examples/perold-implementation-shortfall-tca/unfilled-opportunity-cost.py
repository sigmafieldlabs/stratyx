from stratyx import Tca

cases = [
    ("Full Fill", 10_000.0, 185.20, 140.00),
    ("Passive 60%", 6_000.0, 185.03, -36.00),
]

for label, exec_qty, avg_px, fees in cases:
    r = Tca.evaluate(
        {
            "side": "Buy",
            "target_qty": 10_000.0,
            "executed_qty": exec_qty,
            "decision_price": 185.00,
            "arrival_price": 185.04,
            "avg_fill_price": avg_px,
            "horizon_close_price": 185.80,
            "explicit_fees_cash": fees,
        }
    )
    print(
        f"{label:<11} | impact=${r['execution_impact_cash']:7.2f} "
        f"| opp=${r['opportunity_cost_cash']:7.2f} "
        f"| total={r['total_shortfall_bps']:5.2f} bps"
    )
