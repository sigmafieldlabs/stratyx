use stratyx::prelude::*;

fn main() -> Result<()> {
    let univ = datasets::multi_asset_universe()?;
    let cmp = univ.compare(&[
        (
            "TSMOM 5d",
            StrategySpec::trend_carry().lookback_bars(5).build()?,
        ),
        (
            "TSMOM 15d",
            StrategySpec::trend_carry().lookback_bars(15).build()?,
        ),
        (
            "TSMOM 40d",
            StrategySpec::trend_carry().lookback_bars(40).build()?,
        ),
        (
            "Kalman 1.6z",
            StrategySpec::kalman_pairs()
                .thresholds(1.6, 0.35, 4.0)
                .build()?,
        ),
        (
            "Kalman 2.1z",
            StrategySpec::kalman_pairs()
                .thresholds(2.1, 0.35, 4.0)
                .build()?,
        ),
        ("PIT EPS L/S", StrategySpec::pit_factor("eps", 0.25, 1.0)?),
    ])?;
    println!("{cmp}");
    cmp.show()?;

    for c in &cmp.candidates {
        println!(
            "{:<11} | sr={:5.2} | psr={:5.1}% | dsr={:5.1}%",
            c.strategy_name,
            c.annualized_sharpe,
            c.probabilistic_sharpe_prob * 100.0,
            c.deflated_sharpe_prob * 100.0
        );
    }
    Ok(())
}
