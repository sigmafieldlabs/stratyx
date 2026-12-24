use stratyx::prelude::*;

fn main() -> Result<()> {
    let swaps = [90.0, -290_000.0, 120.0, 110.0, -360_000.0, 85.0];
    let ranges = [
        ("Narrow [3460, 3540]", 3_460.0, 3_540.0, 320_000.0),
        ("Medium [3250, 3750]", 3_250.0, 3_750.0, 200_000.0),
        ("Wide   [2900, 4100]", 2_900.0, 4_100.0, 130_000.0),
    ];

    for (label, lo, hi, liq) in ranges {
        let s =
            simulate_concentrated_amm(3_500.0, 5, lo, hi, liq, 0.5, &swaps)?;
        println!(
            "{label} -> Fees: ${:.2} | LVR: ${:.2} | Net: {:+.2} \
             | Hedges: {} | Ticks: {}",
            s.lp_fees_earned_quote,
            s.cumulative_lvr_quote,
            s.net_fee_minus_lvr_quote,
            s.hedge_trade_count,
            s.ticks_crossed
        );
    }
    Ok(())
}
