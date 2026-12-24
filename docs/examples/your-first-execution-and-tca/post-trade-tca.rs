use stratyx::prelude::*;

fn main() -> Result<()> {
    let tca = datasets::sample_fills_tca()?;
    let sf = &tca.shortfall;
    println!(
        "Delay: ${:.2} | Impact: ${:.2} | Fees: ${:.2} | Opp: ${:.2}",
        sf.delay_cost_cash,
        sf.execution_impact_cash,
        sf.explicit_fees_cash,
        sf.opportunity_cost_cash
    );
    for v in &tca.venue_scorecards {
        println!(
            "{}: {} fills | Rebate {:.2} bps | Net +1s {:.2} bps",
            v.venue, v.fill_count, v.net_rebate_bps, v.net_markout_1s_bps
        );
    }
    print!("{tca}");
    tca.show()?;
    Ok(())
}
