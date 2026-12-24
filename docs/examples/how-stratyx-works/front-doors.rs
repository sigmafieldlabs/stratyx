use stratyx::prelude::*;

fn main() -> Result<()> {
    let feed = datasets::l3_equity_feed()?;
    let universe = datasets::multi_asset_universe()?;
    let mandate = datasets::execution_mandate()?;

    let syms: Vec<String> =
        universe.symbols().iter().map(ToString::to_string).collect();
    let bms = universe.benchmark_names().join(", ");
    let qty = mandate.total_qty as i64;

    println!(
        "L3 feed: {} | {} events",
        feed.symbol(),
        feed.events().len()
    );
    println!(
        "Universe: {} | {} periods | benchmark {}",
        syms.join(", "),
        universe.n_periods(),
        bms
    );
    println!(
        "Mandate: {} | {} shares | {} slices",
        mandate.symbol, qty, mandate.slices
    );
    Ok(())
}
