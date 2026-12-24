use stratyx::prelude::*;

fn main() -> Result<()> {
    let lit_heavy = concat!(
        "fill_ns,venue,symbol,side,qty,fill_price,",
        "mid_at_fill,mid_plus_1s,fee_cash\n",
        "1000,NASDAQ,AAPL,Buy,1600,185.035,185.020,185.032,8.80\n",
        "2000,BATS_LIT,AAPL,Buy,1400,185.042,185.026,185.030,7.70\n",
        "3000,IEX_DARK,AAPL,Buy,500,185.024,185.028,185.040,0.45\n",
        "4000,EDGX_INV,AAPL,Buy,500,185.030,185.028,185.041,-1.40\n",
    );
    let dark_inv_first = concat!(
        "fill_ns,venue,symbol,side,qty,fill_price,",
        "mid_at_fill,mid_plus_1s,fee_cash\n",
        "1000,IEX_DARK,AAPL,Buy,1500,185.016,185.020,185.032,1.35\n",
        "2000,EDGX_INV,AAPL,Buy,1500,185.027,185.025,185.039,-4.20\n",
        "3000,NASDAQ,AAPL,Buy,600,185.035,185.028,185.040,3.30\n",
        "4000,BATS_LIT,AAPL,Buy,400,185.040,185.030,185.034,2.20\n",
    );

    for (label, csv_text) in [
        ("Lit-taker SOR", lit_heavy),
        ("Dark+Inv SOR ", dark_inv_first),
    ] {
        let tca = Tca::from_fills_csv(csv_text)?.build()?;
        let sf = &tca.shortfall;
        println!(
            "{label} -> IS: {:.2} bps (${:.2}) | Fees: ${:.2}",
            sf.total_shortfall_bps,
            sf.total_shortfall_cash,
            sf.explicit_fees_cash
        );
    }
    Ok(())
}
