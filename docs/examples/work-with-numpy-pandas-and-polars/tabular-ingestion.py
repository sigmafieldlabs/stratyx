from stratyx import Feed, Strategy, Tca, Universe

l3_rows = [
    {
        "ts_ns": 1_000_000,
        "action": "add",
        "symbol": "AAPL",
        "order_id": 101,
        "side": "Buy",
        "price": 185.00,
        "qty": 100,
    },
    {
        "ts_ns": 1_000_500,
        "action": "add",
        "symbol": "AAPL",
        "order_id": 102,
        "side": "Sell",
        "price": 185.02,
        "qty": 100,
    },
    {
        "ts_ns": 1_001_000,
        "action": "execute",
        "symbol": "AAPL",
        "order_id": 102,
        "side": "Buy",
        "price": 185.02,
        "qty": 40,
    },
]
feed = Feed.from_l3_dataframe(l3_rows, price_scale=100.0)
print(f"L3 tabular feed: symbol={feed.symbol} events={feed.event_count()}")

bar_rows = []
for day in range(6):
    open_ns = 1_700_000_000_000_000_000 + day * 86_400_000_000_000
    close_ns = open_ns + 23_400_000_000_000
    for sym, base, step in [("AAPL", 185.0, 1.1), ("MSFT", 410.0, -0.8)]:
        px = base + day * step
        bar_rows.append(
            {
                "symbol": sym,
                "open_ns": open_ns,
                "close_ns": close_ns,
                "open": px - 0.4,
                "high": px + 0.9,
                "low": px - 0.8,
                "close": px,
                "volume": 250_000,
            }
        )

pit_rows = [
    {
        "symbol": "AAPL",
        "period_end_ns": 1_698_000_000_000_000_000,
        "known_at_ns": 1_700_000_000_000_000_000,
        "metric": "eps",
        "value": 6.45,
    },
    {
        "symbol": "MSFT",
        "period_end_ns": 1_698_000_000_000_000_000,
        "known_at_ns": 1_700_000_000_000_000_000,
        "metric": "eps",
        "value": 2.95,
    },
]
univ = Universe.from_dataframe(bar_rows, fundamentals_table=pit_rows)
bt = univ.backtest(Strategy.pit_factor("eps", quantile_fraction=0.5))
print(
    f"PIT tabular universe: symbols={univ.symbols()} "
    f"periods={univ.n_periods} final=${bt.final_equity:.2f}"
)

fill_rows = [
    {
        "fill_ns": 1_000_100,
        "venue": "IEX_DARK",
        "symbol": "AAPL",
        "side": "Buy",
        "qty": 600.0,
        "fill_price": 185.01,
        "mid_at_fill": 185.01,
        "mid_plus_1s": 185.03,
        "fee_cash": 1.20,
    },
    {
        "fill_ns": 1_000_400,
        "venue": "NASDAQ",
        "symbol": "AAPL",
        "side": "Buy",
        "qty": 400.0,
        "fill_price": 185.04,
        "mid_at_fill": 185.03,
        "mid_plus_1s": 185.02,
        "fee_cash": -0.80,
    },
]
tca = Tca.from_dataframe(
    fill_rows,
    target_qty=1000.0,
    benchmarks=(185.00, 185.01, 185.05),
)
tca.show()
print(
    f"Tabular TCA: IS={tca.total_shortfall_bps:.2f} bps "
    f"(${tca.total_shortfall_cash:.2f}) venues={len(tca.venue_scorecards)}"
)
