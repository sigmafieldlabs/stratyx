use stratyx::prelude::*;

fn main() -> Result<()> {
    let feed = datasets::l3_equity_feed()?;
    let spec = StrategySpec::MlMicrostructure {
        entry_threshold: 0.45,
        ofi_weight: 0.65,
        imbalance_weight: 0.35,
        order_lots: 20,
    };

    let run = feed.replay(spec).build()?;
    println!("{run}");
    run.show()?;
    println!(
        "fills={} | maker_ratio={:.1}% | net_pnl=${:.2}",
        run.results.fill_count,
        run.results.maker_fill_ratio * 100.0,
        run.results.net_pnl_cash
    );
    Ok(())
}
