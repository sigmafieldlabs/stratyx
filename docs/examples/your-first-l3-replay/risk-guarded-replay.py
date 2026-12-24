import stratyx as sx

feed = sx.datasets.l3_equity_feed()
strategy = sx.Strategy.avellaneda_stoikov(
    risk_aversion_gamma=0.02,
    quote_lots=40,
    max_inventory_lots=250,
)
risk = sx.RiskPolicy.create(
    max_order_lots=15,
    max_position_lots=60,
    price_collar_whole_bps=150,
    max_drawdown_cash=25000.0,
    max_otr=20.0,
)

base = feed.replay(strategy)
guarded = feed.replay(strategy, risk=risk)
print(
    f"Unconstrained -> Fills: {base.fill_count}"
    f" | End inv: {base.final_inventory_lots} lots"
    f" | Net PnL: ${base.net_pnl_cash:.2f}"
)
print(
    f"Risk-guarded  -> Fills: {guarded.fill_count}"
    f" | End inv: {guarded.final_inventory_lots} lots"
    f" | Net PnL: ${guarded.net_pnl_cash:.2f}"
)
