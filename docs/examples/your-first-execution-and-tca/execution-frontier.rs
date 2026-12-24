use stratyx::prelude::*;

fn main() -> Result<()> {
    let feed = datasets::l3_equity_feed()?;
    let mandate = datasets::execution_mandate()?;
    let methods = [
        ExecMethod::Twap,
        ExecMethod::Vwap {
            u_shape_curvature: 1.2,
        },
        ExecMethod::AlmgrenChriss {
            risk_aversion_lambda: 0.0001,
            alpha_drift: 0.0,
        },
        ExecMethod::ObizhaevaWang {
            resilience_rho: 0.15,
        },
    ];
    let frontier = feed.compare_execution(&mandate, &methods)?;

    for row in &frontier.trajectories {
        println!(
            "{}: IS {:.2} bps | Std {:.2} bps",
            row.label, row.expected_shortfall_bps, row.timing_risk_std_bps
        );
    }
    print!("{frontier}");
    frontier.show()?;
    Ok(())
}
