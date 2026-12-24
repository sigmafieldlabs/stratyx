use stratyx::prelude::*;

fn main() -> Result<()> {
    let feed = datasets::l3_equity_feed()?;
    let mandate = OrderMandate::sell("AAPL", 40_000.0)
        .horizon(40.0, 8)
        .arrival_price(185.0)
        .volatility_per_min(0.15)
        .impact(3.0e-5, 5.0e-6)
        .build()?;

    let cmp = feed.compare_execution(
        &mandate,
        &[
            ExecMethod::Twap,
            ExecMethod::Pov { target_rate: 0.12 },
            ExecMethod::Vwap {
                u_shape_curvature: 1.4,
            },
        ],
    )?;
    println!("{cmp}");
    cmp.show()?;

    for traj in &cmp.trajectories {
        let rem_mid = traj.remaining_inventory[4];
        println!(
            "{:<12} | mid_rem={:8.1} is={:.2} bps",
            traj.label, rem_mid, traj.expected_shortfall_bps
        );
    }
    Ok(())
}
