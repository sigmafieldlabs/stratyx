import json
from stratyx import (
    ExecMethod,
    OrderMandate,
    RiskPolicy,
    Strategy,
    ValidationError,
    datasets,
)

strategy_json = json.dumps(
    Strategy.avellaneda_stoikov(
        risk_aversion_gamma=0.05,
        intensity_kappa=1.2,
        volatility_ticks=2.0,
        horizon_sec=30.0,
        quote_lots=25,
        max_inventory_lots=200,
        hysteresis_ticks=1,
    )
)
risk_json = json.dumps(
    RiskPolicy.create(
        max_order_lots=50,
        max_position_lots=200,
        price_collar_whole_bps=150,
        max_drawdown_cash=50000.0,
        max_otr=20.0,
    )
)

feed = datasets.l3_equity_feed()
replay = feed.replay(strategy_json, risk_json)
print(
    f"Persisted AS JSON: fills={replay.fill_count} "
    f"end_inv={replay.final_inventory_lots:+d} pnl=${replay.net_pnl_cash:+.2f}"
)

mandate_json = json.dumps(
    OrderMandate.buy(
        "AAPL",
        25000.0,
        horizon_minutes=30.0,
        slices=6,
        arrival_price=185.00,
    )
)
methods_json = json.dumps(
    [ExecMethod.twap(), ExecMethod.almgren_chriss(0.0001, 0.0)]
)
exec_out = feed.compare_execution(mandate_json, methods_json)
for tr in exec_out.trajectories:
    print(
        f"  {tr['label']:<24} IS={tr['expected_shortfall_bps']:.2f} bps "
        f"risk={tr['timing_risk_std_bps']:.2f} bps"
    )

bad_json = (
    '{"type":"kalman_pairs","entry_z":0.5,"exit_z":1.2,'
    '"stop_z":0.4,"gross_leverage":-1.0}'
)
try:
    datasets.multi_asset_universe().backtest(bad_json)
except ValidationError as err:
    paths = ", ".join(issue["path"] for issue in err.issues)
    print(f"Rejected invalid JSON ({len(err.issues)} issues): {paths}")
