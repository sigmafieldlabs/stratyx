import stratyx as sx

feeds = [
    ("Equity MBO", sx.datasets.l3_equity_feed()),
    ("Crypto Perp", sx.datasets.l3_crypto_perp_feed()),
    ("FX Spot ECN", sx.datasets.l3_fx_spot_feed()),
]
for label, feed in feeds:
    print(f"{label}: {feed.symbol} | {feed.event_count()} events")

for name in ("aapl_l3.csv", "multi_venue_fills.csv", "pit_fundamentals.csv"):
    rows = len(sx.datasets.file(name).strip().splitlines()) - 1
    print(f"Fixture {name}: {rows} rows")
