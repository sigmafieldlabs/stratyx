use stratyx::prelude::*;

fn main() -> Result<()> {
    let feed = datasets::l3_equity_feed()?;
    let strategy = StrategySpec::avellaneda_stoikov()
        .risk_aversion(0.02)
        .quote_lots(40)
        .max_inventory_lots(250)
        .build()?;
    let risk = RiskPolicy::builder()
        .max_order_lots(15)
        .max_position_lots(60)
        .price_collar_whole_bps(150)
        .max_drawdown_cash(25_000.0)
        .max_otr(20.0)
        .build()?;

    let base = feed.replay(strategy.clone()).build()?;
    let guarded = feed.replay(strategy).risk_policy(risk).build()?;
    println!(
        "Unconstrained -> Fills: {} | End inv: {} lots | Net PnL: ${:.2}",
        base.results.fill_count,
        base.results.final_inventory_lots,
        base.results.net_pnl_cash
    );
    println!(
        "Risk-guarded  -> Fills: {} | End inv: {} lots | Net PnL: ${:.2}",
        guarded.results.fill_count,
        guarded.results.final_inventory_lots,
        guarded.results.net_pnl_cash
    );
    Ok(())
}
