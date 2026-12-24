import stratyx as sx

fills_csv = sx.datasets.file("multi_venue_fills.csv")
tca = sx.Tca.from_fills_csv(fills_csv)

for v in tca.venue_scorecards:
    print(
        f"{v['venue']}: share {v['volume_share'] * 100:.1f}%"
        f" | spread {v['spread_capture_bps']:+.2f} bps"
        f" | adv1s {v['adverse_selection_1s_bps']:+.2f} bps"
        f" | net {v['net_markout_1s_bps']:+.2f} bps"
    )
print(tca, end="")
tca.show()
