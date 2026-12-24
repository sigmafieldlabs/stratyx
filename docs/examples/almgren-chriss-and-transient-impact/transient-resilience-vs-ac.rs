use stratyx::prelude::*;

fn main() -> Result<()> {
    let feed = datasets::l3_equity_feed()?;
    let mandate = datasets::execution_mandate()?;

    let cmp = feed.compare_execution(
        &mandate,
        &[
            ExecMethod::AlmgrenChriss {
                risk_aversion_lambda: 1e-4,
                alpha_drift: 0.0,
            },
            ExecMethod::AlmgrenChriss {
                risk_aversion_lambda: 1e-4,
                alpha_drift: 0.004,
            },
            ExecMethod::ObizhaevaWang {
                resilience_rho: 0.18,
            },
        ],
    )?;
    println!("{cmp}");
    cmp.show()?;

    for traj in &cmp.trajectories {
        let s = &traj.child_trade_sizes;
        println!(
            "{:<26} | s1={:7.1} s5={:6.1} s10={:7.1}",
            traj.label, s[0], s[4], s[9]
        );
    }
    Ok(())
}
