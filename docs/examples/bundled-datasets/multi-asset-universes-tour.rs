use stratyx::prelude::*;

fn main() -> Result<()> {
    let universes = [
        ("Equities + PIT", datasets::multi_asset_universe()?),
        (
            "Macro Futures",
            datasets::multi_asset_macro_futures_universe()?,
        ),
        ("Rates & Credit", datasets::rates_credit_rv_universe()?),
    ];
    for (label, univ) in &universes {
        let syms: Vec<String> =
            univ.symbols().iter().map(ToString::to_string).collect();
        let bms = if univ.benchmark_names().is_empty() {
            String::from("none")
        } else {
            univ.benchmark_names().join(", ")
        };
        println!(
            "{label}: {} | {} periods | benchmarks: {bms}",
            syms.join(", "),
            univ.n_periods()
        );
    }
    Ok(())
}
