use stratyx::prelude::*;

fn main() -> Result<()> {
    let perp_feed = datasets::l3_crypto_perp_feed()?;
    let spec = StrategySpec::glft()
        .risk_aversion(0.6)
        .sigma_ticks(0.8)
        .arrival_intensity(2.0, 1.2)
        .inventory_bounds(15, 60)
        .build()?;
    let run = perp_feed.replay(spec).build()?;

    println!(
        "{} GLFT -> Fills: {} | Maker: {:.1}% \
         | End inv: {} lots | PnL: ${:.2}",
        perp_feed.symbol(),
        run.results.fill_count,
        run.results.maker_fill_ratio * 100.0,
        run.results.final_inventory_lots,
        run.results.net_pnl_cash
    );
    print!("{run}");
    run.show()?;
    Ok(())
}
