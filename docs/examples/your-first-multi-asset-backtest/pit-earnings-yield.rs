use stratyx::prelude::*;

fn main() -> Result<()> {
    let universe = datasets::multi_asset_universe()?;
    let strategy = StrategySpec::pit_factor("eps", 0.25, 1.0)?;
    let run = universe.backtest(strategy).benchmark("SPY").build()?;

    println!(
        "Sharpe: {:.2} | MaxDD: {:.2}% | Costs: ${:.0} | Final: ${:.0}",
        run.results.annualized_sharpe,
        run.results.max_drawdown_pct,
        run.results.total_cost_cash,
        run.results.final_equity
    );
    print!("{run}");
    run.show()?;
    Ok(())
}
