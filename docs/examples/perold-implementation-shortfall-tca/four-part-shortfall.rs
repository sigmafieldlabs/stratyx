use stratyx::analytics::ImplementationShortfallInput;
use stratyx::prelude::*;

fn main() -> Result<()> {
    let res = ImplementationShortfallBreakdown::compute(
        &ImplementationShortfallInput {
            side: Side::Buy,
            target_qty: 10_000.0,
            executed_qty: 10_000.0,
            decision_price: 185.00,
            arrival_price: 185.06,
            avg_fill_price: 185.19,
            horizon_close_price: 185.35,
            explicit_fees_cash: 125.00,
        },
    )?;

    println!("delay_cost        : ${:8.2}", res.delay_cost_cash);
    println!("execution_impact  : ${:8.2}", res.execution_impact_cash);
    println!("explicit_fees     : ${:8.2}", res.explicit_fees_cash);
    println!("opportunity_cost  : ${:8.2}", res.opportunity_cost_cash);
    println!(
        "total_shortfall   : ${:8.2} ({:.2} bps)",
        res.total_shortfall_cash, res.total_shortfall_bps
    );
    Ok(())
}
