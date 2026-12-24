use stratyx::prelude::*;

fn main() -> Result<()> {
    let feeds = [
        ("Equity MBO", datasets::l3_equity_feed()?),
        ("Crypto Perp", datasets::l3_crypto_perp_feed()?),
        ("FX Spot ECN", datasets::l3_fx_spot_feed()?),
    ];
    for (label, feed) in &feeds {
        println!(
            "{label}: {} | {} events",
            feed.symbol(),
            feed.events().len()
        );
    }

    for name in [
        "aapl_l3.csv",
        "multi_venue_fills.csv",
        "pit_fundamentals.csv",
    ] {
        let rows = datasets::file(name)?.trim().lines().count() - 1;
        println!("Fixture {name}: {rows} rows");
    }
    Ok(())
}
