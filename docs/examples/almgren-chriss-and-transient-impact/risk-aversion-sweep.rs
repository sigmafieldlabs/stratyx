use stratyx::prelude::*;

fn main() -> Result<()> {
    for (tag, lam) in [("1e-06", 1e-6), ("1e-04", 1e-4), ("5e-04", 5e-4)] {
        let inv = almgren_chriss_inventory_schedule(
            50_000.0, 30.0, 6, 0.14, 2.5e-5, lam,
        )?;
        let first_pct = ((inv[0] - inv[1]) / inv[0]) * 100.0;
        println!(
            "lambda={tag} | slice1={first_pct:5.1}% | mid_inv={:7.0}",
            inv[3]
        );
    }

    let feed = datasets::l3_equity_feed()?;
    let mandate = datasets::execution_mandate()?;
    let cmp = feed.compare_execution(
        &mandate,
        &[
            ExecMethod::AlmgrenChriss {
                risk_aversion_lambda: 1e-6,
                alpha_drift: 0.0,
            },
            ExecMethod::AlmgrenChriss {
                risk_aversion_lambda: 1e-4,
                alpha_drift: 0.0,
            },
            ExecMethod::AlmgrenChriss {
                risk_aversion_lambda: 5e-4,
                alpha_drift: 0.0,
            },
        ],
    )?;
    println!("{cmp}");
    cmp.show()?;
    Ok(())
}
