from stratyx import Tca, datasets

csv_text = datasets.file("multi_venue_fills.csv")
tca = Tca.from_fills_csv(csv_text)
print(tca)
tca.show()

for v in tca.venue_scorecards:
    print(
        f"{v['venue']:<8} | share={v['volume_share'] * 100.0:4.1f}% "
        f"| adv_1s={v['adverse_selection_1s_bps']:5.2f} "
        f"| net_1s={v['net_markout_1s_bps']:5.2f} bps"
    )
