use stratyx::prelude::*;

fn main() -> Result<()> {
    let univ = datasets::rates_credit_rv_universe()?;
    let bt = univ
        .backtest(StrategySpec::johansen_basket(45, 1.8, 0.35, 1.2)?)
        .benchmark("equal_weight")
        .build()?;
    println!("{bt}");
    bt.show()?;
    println!(
        "assets={} | periods={} | costs=${:.2}",
        univ.symbols().len(),
        univ.n_periods(),
        bt.results.total_cost_cash
    );
    Ok(())
}
