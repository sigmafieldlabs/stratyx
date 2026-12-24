use stratyx::prelude::*;

fn main() -> Result<()> {
    let universe = datasets::multi_asset_universe()?;
    let strategy = StrategySpec::trend_carry()
        .lookback_bars(40)
        .carry_weight(0.25)
        .target_annual_vol(0.12)
        .build()?;
    let run = universe.backtest(strategy).benchmark("SPY").build()?;

    println!(
        "Sharpe: {:.2} | PSR: {:.1}% | MaxDD: {:.2}% | Final: ${:.0}",
        run.results.annualized_sharpe,
        run.results.probabilistic_sharpe_prob * 100.0,
        run.results.max_drawdown_pct,
        run.results.final_equity
    );
    print!("{run}");
    run.show()?;
    Ok(())
}
