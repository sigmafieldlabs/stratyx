use stratyx::prelude::*;

fn main() -> Result<()> {
    let feed = datasets::l3_equity_feed()?;
    let mut runs = Vec::new();
    for gamma in [0.01, 0.05, 0.12] {
        let spec = StrategySpec::avellaneda_stoikov()
            .risk_aversion(gamma)
            .quote_lots(25)
            .max_inventory_lots(250)
            .hysteresis_ticks(1)
            .build()?;
        let run = feed.replay(spec).build()?;
        println!(
            "gamma={gamma:.2} -> Fills: {} | Maker: {:.1}% \
             | End inv: {} lots | PnL: ${:.2}",
            run.results.fill_count,
            run.results.maker_fill_ratio * 100.0,
            run.results.final_inventory_lots,
            run.results.net_pnl_cash
        );
        runs.push(run);
    }

    print!("{}", runs[1]);
    runs[1].show()?;
    Ok(())
}
