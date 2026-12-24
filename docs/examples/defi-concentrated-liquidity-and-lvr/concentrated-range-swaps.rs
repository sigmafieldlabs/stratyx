use stratyx::prelude::*;

fn main() -> Result<()> {
    let swaps = [
        18.0, -55_000.0, 22.0, -68_000.0, -45_000.0, 16.0, -52_000.0, 19.0,
    ];
    let sim = simulate_concentrated_amm(
        3_500.0, 5, 3_250.0, 3_750.0, 250_000.0, 0.5, &swaps,
    )?;

    println!(
        "Spot: ${:.2} -> ${:.2} | Ticks crossed: {}",
        sim.initial_spot, sim.final_spot, sim.ticks_crossed
    );
    println!(
        "LP fees: ${:.2} | LVR: ${:.2} | Net: {:+.2}",
        sim.lp_fees_earned_quote,
        sim.cumulative_lvr_quote,
        sim.net_fee_minus_lvr_quote
    );
    println!(
        "Final LP delta: {:.3} ETH | CEX hedges: {}",
        sim.final_lp_delta, sim.hedge_trade_count
    );
    Ok(())
}
