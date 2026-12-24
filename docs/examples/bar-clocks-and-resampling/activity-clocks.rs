use stratyx::prelude::*;

fn main() -> Result<()> {
    let feed = datasets::l3_equity_feed()?;
    let clocks = [
        ("Tick(12)", BarSpec::Tick { trades_per_bar: 12 }),
        (
            "Volume(2200)",
            BarSpec::Volume {
                lots_per_bar: LotQty(2200),
            },
        ),
        (
            "Dollar(35M)",
            BarSpec::Dollar {
                tick_lots_per_bar: 35_000_000,
            },
        ),
    ];

    for (label, spec) in clocks {
        let bars = feed.resample(spec);
        let first_px = (bars[0].close.0 as f64) / 100.0;
        let last_px = (bars[bars.len() - 1].close.0 as f64) / 100.0;
        let vol0 = bars[0].volume.0;
        println!(
            "{label}: {} bars | first ${first_px:.2} ({vol0} lots) \
             | last ${last_px:.2}",
            bars.len()
        );
    }
    Ok(())
}
