import stratyx as sx

hdr = (
    "fill_ns,venue,symbol,side,qty,fill_price,"
    "mid_at_fill,mid_plus_1s,fee_cash\n"
)
lit_heavy = (
    hdr
    + "1000,NASDAQ,AAPL,Buy,1600,185.035,185.020,185.032,8.80\n"
    + "2000,BATS_LIT,AAPL,Buy,1400,185.042,185.026,185.030,7.70\n"
    + "3000,IEX_DARK,AAPL,Buy,500,185.024,185.028,185.040,0.45\n"
    + "4000,EDGX_INV,AAPL,Buy,500,185.030,185.028,185.041,-1.40\n"
)
dark_inv_first = (
    hdr
    + "1000,IEX_DARK,AAPL,Buy,1500,185.016,185.020,185.032,1.35\n"
    + "2000,EDGX_INV,AAPL,Buy,1500,185.027,185.025,185.039,-4.20\n"
    + "3000,NASDAQ,AAPL,Buy,600,185.035,185.028,185.040,3.30\n"
    + "4000,BATS_LIT,AAPL,Buy,400,185.040,185.030,185.034,2.20\n"
)

for label, csv_text in [
    ("Lit-taker SOR", lit_heavy),
    ("Dark+Inv SOR ", dark_inv_first),
]:
    tca = sx.Tca.from_fills_csv(csv_text)
    fees = tca.shortfall["explicit_fees_cash"]
    print(
        f"{label} -> IS: {tca.total_shortfall_bps:.2f} bps"
        f" (${tca.total_shortfall_cash:.2f}) | Fees: ${fees:.2f}"
    )
