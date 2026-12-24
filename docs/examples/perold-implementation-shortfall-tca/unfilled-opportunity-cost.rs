use stratyx::analytics::ImplementationShortfallInput;
use stratyx::prelude::*;

fn main() -> Result<()> {
    let cases = [
        ("Full Fill", 10_000.0, 185.20, 140.00),
        ("Passive 60%", 6_000.0, 185.03, -36.00),
    ];

    for (label, exec_qty, avg_px, fees) in cases {
        let r = ImplementationShortfallBreakdown::compute(
            &ImplementationShortfallInput {
                side: Side::Buy,
                target_qty: 10_000.0,
                executed_qty: exec_qty,
                decision_price: 185.00,
                arrival_price: 185.04,
                avg_fill_price: avg_px,
                horizon_close_price: 185.80,
                explicit_fees_cash: fees,
            },
        )?;
        println!(
            "{label:<11} | impact=${:7.2} | opp=${:7.2} | total={:5.2} bps",
            r.execution_impact_cash,
            r.opportunity_cost_cash,
            r.total_shortfall_bps
        );
    }
    Ok(())
}
