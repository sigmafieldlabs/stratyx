use stratyx::prelude::*;

fn main() -> Result<()> {
    let feed = datasets::l3_equity_feed()?;
    let strategy = StrategySpec::avellaneda_stoikov()
        .risk_aversion(0.05)
        .quote_lots(25)
        .max_inventory_lots(250)
        .hysteresis_ticks(1)
        .build()?;
    let run = feed.replay(strategy).build()?;

    println!(
        "Net PnL: ${:.2} | Fills: {} | Maker: {:.1}% | End inv: {} lots",
        run.results.net_pnl_cash,
        run.results.fill_count,
        run.results.maker_fill_ratio * 100.0,
        run.results.final_inventory_lots
    );
    print!("{run}");
    run.show()?;
    Ok(())
}
