use stratyx::prelude::*;
use stratyx::sim::ValidationSplitMode;

fn main() -> Result<()> {
    let univ = datasets::multi_asset_universe()?;
    let candidates = [
        (
            "TSMOM 10d",
            StrategySpec::trend_carry().lookback_bars(10).build()?,
        ),
        (
            "TSMOM 30d",
            StrategySpec::trend_carry().lookback_bars(30).build()?,
        ),
        (
            "Kalman 1.9z",
            StrategySpec::kalman_pairs()
                .thresholds(1.9, 0.35, 4.0)
                .build()?,
        ),
        ("PIT EPS L/S", StrategySpec::pit_factor("eps", 0.25, 1.0)?),
    ];

    let holdout = univ.walk_forward(
        ValidationSplitMode::Holdout { train_periods: 520 },
        &candidates,
    )?;
    let anchored = univ.walk_forward(
        ValidationSplitMode::AnchoredWalkForward {
            initial_train_periods: 360,
            test_periods: 130,
        },
        &candidates,
    )?;
    for (tag, run) in [("Holdout", &holdout), ("Anchored", &anchored)] {
        println!(
            "{tag:<8} | is={:.2} | oos={:.2} | ret={:.2}",
            run.validation.mean_is_sharpe,
            run.validation.oos_sharpe,
            run.validation.sharpe_retention_ratio
        );
    }
    println!("{anchored}");
    anchored.show()?;
    Ok(())
}
