use stratyx::prelude::*;

fn main() -> Result<()> {
    let fills_csv = datasets::file("multi_venue_fills.csv")?;
    let tca = Tca::from_fills_csv(fills_csv)?.build()?;

    for v in &tca.venue_scorecards {
        println!(
            "{}: share {:.1}% | spread {:+.2} bps \
             | adv1s {:+.2} bps | net {:+.2} bps",
            v.venue,
            v.volume_share * 100.0,
            v.spread_capture_bps,
            v.adverse_selection_1s_bps,
            v.net_markout_1s_bps
        );
    }
    print!("{tca}");
    tca.show()?;
    Ok(())
}
