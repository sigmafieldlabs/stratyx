use stratyx::prelude::*;

fn main() -> Result<()> {
    let feed = datasets::l3_equity_feed()?;
    let mandate = OrderMandate::buy("AAPL", 50_000.0)
        .horizon(30.0, 10)
        .arrival_price(185.0)
        .volatility_per_min(0.14)
        .impact(2.5e-5, 4.0e-6)
        .build()?;

    let cmp = feed.compare_execution(
        &mandate,
        &[
            ExecMethod::Twap,
            ExecMethod::Vwap {
                u_shape_curvature: 1.4,
            },
        ],
    )?;
    println!("{cmp}");
    cmp.show()?;

    for traj in &cmp.trajectories {
        let s = &traj.child_trade_sizes;
        println!(
            "{:<12} | open={:7.1} mid={:7.1} close={:7.1}",
            traj.label, s[0], s[4], s[9]
        );
    }
    Ok(())
}
