import stratyx as sx

feed = sx.datasets.l3_equity_feed()
clocks = [
    ("Tick(12)", {"Tick": {"trades_per_bar": 12}}),
    ("Volume(2200)", {"Volume": {"lots_per_bar": 2200}}),
    ("Dollar(35M)", {"Dollar": {"tick_lots_per_bar": 35000000}}),
]

for label, spec in clocks:
    bars = feed.resample(spec)
    first_px = bars[0]["close"] / 100.0
    last_px = bars[-1]["close"] / 100.0
    vol0 = bars[0]["volume"]
    print(
        f"{label}: {len(bars)} bars"
        f" | first ${first_px:.2f} ({vol0} lots)"
        f" | last ${last_px:.2f}"
    )
