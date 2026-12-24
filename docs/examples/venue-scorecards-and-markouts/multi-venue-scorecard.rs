use stratyx::prelude::*;

fn main() -> Result<()> {
    let csv_text = datasets::file("multi_venue_fills.csv")?;
    let tca = Tca::from_fills_csv(csv_text)?.build()?;
    println!("{tca}");
    tca.show()?;

    for v in &tca.venue_scorecards {
        println!(
            "{:<8} | share={:4.1}% | adv_1s={:5.2} | net_1s={:5.2} bps",
            v.venue,
            v.volume_share * 100.0,
            v.adverse_selection_1s_bps,
            v.net_markout_1s_bps
        );
    }
    Ok(())
}
