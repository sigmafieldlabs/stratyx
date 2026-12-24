from stratyx import Tca

blotter_csv = (
    "fill_ns,venue,symbol,side,qty,fill_price,"
    "mid_at_fill,mid_plus_1s,fee_cash\n"
    "1792071001000000000,IEX_DARK,AAPL,Buy,1200,"
    "185.000,185.005,185.022,1.20\n"
    "1792071002000000000,EDGX_INV,AAPL,Buy,1000,"
    "185.010,185.010,184.960,-2.80\n"
    "1792071003000000000,NASDAQ,AAPL,Buy,1400,"
    "185.020,185.012,185.026,4.20\n"
    "1792071004000000000,BATS_LIT,AAPL,Buy,1400,"
    "185.040,185.020,184.965,5.60\n"
)

tca = Tca.from_fills_csv(blotter_csv)
print(tca)
tca.show()

for v in tca.venue_scorecards:
    tag = "TOXIC" if v["adverse_selection_1s_bps"] < -1.0 else "CLEAN"
    print(
        f"{v['venue']:<8} | {tag} | spread={v['spread_capture_bps']:5.2f} "
        f"| net_1s={v['net_markout_1s_bps']:5.2f} bps"
    )
