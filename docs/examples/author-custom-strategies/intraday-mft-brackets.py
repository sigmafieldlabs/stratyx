from stratyx import run_mft_bars_backtest

bars_csv = (
    "symbol,open_ns,close_ns,open,high,low,close,volume\n"
    "AAPL,1700000000000000000,1700000300000000000,"
    "185.00,185.40,184.80,185.10,50000\n"
    "NVDA,1700000000000000000,1700000300000000000,"
    "120.00,120.50,119.70,120.10,80000\n"
    "AAPL,1700000300000000000,1700000600000000000,"
    "185.15,187.40,185.05,187.10,62000\n"
    "NVDA,1700000300000000000,1700000600000000000,"
    "120.05,120.20,117.80,118.10,95000\n"
    "AAPL,1700000600000000000,1700000900000000000,"
    "187.10,187.60,186.90,187.40,54000\n"
    "NVDA,1700000600000000000,1700000900000000000,"
    "118.10,118.60,117.90,118.40,70000\n"
)
entered = set()


def on_bar(ctx, bar):
    if bar.symbol not in entered:
        entered.add(bar.symbol)
        tp = bar.close * 1.01
        sl = bar.close * 0.985
        ctx.submit_bracket(bar.symbol, "Buy", tp, sl, 100)


res = run_mft_bars_backtest(
    bars_csv, on_bar, initial_cash=100_000.0
)
end_eq = res["net_equity_curve"][-1]
pos = res["final_positions_lots"]
print(
    f"fills={len(res['fills'])} | end_equity=${end_eq:.2f} "
    f"| fees=${res['total_fees_cash']:.2f}"
)
aapl = pos.get("AAPL", 0)
nvda = pos.get("NVDA", 0)
print(f"final_lots: AAPL={aapl} NVDA={nvda}")
