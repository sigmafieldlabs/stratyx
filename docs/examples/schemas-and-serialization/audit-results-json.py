import json
from stratyx import Strategy, Tca, datasets

universe = datasets.multi_asset_universe()
bt = universe.backtest(
    Strategy.kalman_pairs(
        entry_z=1.75, exit_z=0.35, stop_z=4.0, gross_leverage=1.0
    ),
    benchmark="SPY",
)

audit_payload = json.loads(json.dumps(bt.results))
rm = audit_payload["risk_metrics"]
print(
    f"Audit Backtest JSON: strategy='{audit_payload['strategy_name']}' "
    f"points={len(audit_payload['equity_curve'])} "
    f"final=${audit_payload['final_equity']:.2f}"
)
print(
    f"  Sharpe={audit_payload['annualized_sharpe']:.2f} "
    f"PSR={audit_payload['probabilistic_sharpe_prob'] * 100:.1f}% "
    f"CF_VaR99={rm['cornish_fisher_var_99'] * 100:.2f}%"
)

tca_req = {
    "side": "Buy",
    "target_qty": 10000.0,
    "executed_qty": 9500.0,
    "decision_price": 185.00,
    "arrival_price": 185.04,
    "avg_fill_price": 185.12,
    "horizon_close_price": 185.30,
    "explicit_fees_cash": 19.00,
}
tca_res = Tca.evaluate(json.dumps(tca_req))
print(
    f"Audit TCA JSON: delay=${tca_res['delay_cost_cash']:.2f} "
    f"impact=${tca_res['execution_impact_cash']:.2f} "
    f"opp=${tca_res['opportunity_cost_cash']:.2f} "
    f"total={tca_res['total_shortfall_bps']:.2f} bps"
)
