use stratyx::prelude::*;

fn main() -> Result<()> {
    let univ = datasets::multi_asset_universe()?;
    let bt = univ
        .backtest(
            StrategySpec::kalman_pairs()
                .thresholds(1.9, 0.4, 4.2)
                .gross_leverage(0.8)
                .build()?,
        )
        .benchmark("SPY")
        .build()?;
    println!("{bt}");
    bt.show()?;
    println!(
        "sharpe={:.2} | psr={:.1}% | costs=${:.2}",
        bt.results.annualized_sharpe,
        bt.results.probabilistic_sharpe_prob * 100.0,
        bt.results.total_cost_cash
    );
    Ok(())
}
