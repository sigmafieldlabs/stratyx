import stratyx as sx

feed = sx.datasets.l3_equity_feed()
clocks = [
    (
        "VolumeImbalance(250)",
        {"VolumeImbalance": {"abs_volume_imbalance": 250}},
    ),
    ("TickRun(3)", {"TickRun": {"run_trades_threshold": 3}}),
]

for label, spec in clocks:
    bars = feed.resample(spec)
    mean_tr = sum(b["trade_count"] for b in bars) / len(bars)
    sv0 = bars[0]["signed_volume"]
    last_px = bars[-1]["close"] / 100.0
    print(
        f"{label}: {len(bars)} bars"
        f" | mean {mean_tr:.1f} trades"
        f" | bar0 signed {sv0} | last ${last_px:.2f}"
    )
