import stratyx as sx

feed = sx.datasets.l3_equity_feed()
universe = sx.datasets.multi_asset_universe()
mandate = sx.datasets.execution_mandate()

syms = ", ".join(universe.symbols())
bms = ", ".join(universe.benchmark_names())
qty = int(mandate["total_qty"])

sym = mandate["symbol"]
sl = mandate["slices"]
print(f"L3 feed: {feed.symbol} | {feed.event_count()} events")
print(f"Universe: {syms} | {universe.n_periods} periods | benchmark {bms}")
print(f"Mandate: {sym} | {qty} shares | {sl} slices")
