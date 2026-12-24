use stratyx::prelude::*;

fn main() -> Result<()> {
    let feed = datasets::l3_equity_feed()?;
    let mut runs = Vec::new();
    for h_ticks in [1, 2, 4] {
        let spec = StrategySpec::avellaneda_stoikov()
            .risk_aversion(0.05)
            .volatility_ticks(1.2)
            .quote_lots(25)
            .hysteresis_ticks(h_ticks)
            .build()?;
        let run = feed.replay(spec).build()?;
        println!(
            "hysteresis={h_ticks}t -> Orders: {} | Fills: {} \
             | End inv: {} lots | PnL: ${:.2}",
            run.results.orders_submitted,
            run.results.fill_count,
            run.results.final_inventory_lots,
            run.results.net_pnl_cash
        );
        runs.push(run);
    }

    runs[1].show()?;
    Ok(())
}
