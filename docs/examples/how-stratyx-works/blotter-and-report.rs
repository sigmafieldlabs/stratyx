use stratyx::prelude::*;

fn main() -> Result<()> {
    let tca = datasets::sample_fills_tca()?;
    println!(
        "Shortfall: {:.2} bps (${:.2}) across {} venues",
        tca.shortfall.total_shortfall_bps,
        tca.shortfall.total_shortfall_cash,
        tca.venue_scorecards.len()
    );
    print!("{tca}");
    tca.show()?;
    Ok(())
}
