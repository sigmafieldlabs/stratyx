from stratyx import Tca

res = Tca.evaluate(
    {
        "side": "Buy",
        "target_qty": 10_000.0,
        "executed_qty": 10_000.0,
        "decision_price": 185.00,
        "arrival_price": 185.06,
        "avg_fill_price": 185.19,
        "horizon_close_price": 185.35,
        "explicit_fees_cash": 125.00,
    }
)

print(f"delay_cost        : ${res['delay_cost_cash']:8.2f}")
print(f"execution_impact  : ${res['execution_impact_cash']:8.2f}")
print(f"explicit_fees     : ${res['explicit_fees_cash']:8.2f}")
print(f"opportunity_cost  : ${res['opportunity_cost_cash']:8.2f}")
print(
    f"total_shortfall   : ${res['total_shortfall_cash']:8.2f} "
    f"({res['total_shortfall_bps']:.2f} bps)"
)
