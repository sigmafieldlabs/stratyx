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

    let wf = univ.walk_forward(
        ValidationSplitMode::RollingWalkForward {
            train_periods: 252,
            test_periods: 126,
        },
        &candidates,
    )?;
    println!("{wf}");
    wf.show()?;
    println!(
        "folds={} | mean_is={:.2} | oos={:.2} | retention={:.2}",
        wf.validation.folds.len(),
        wf.validation.mean_is_sharpe,
        wf.validation.oos_sharpe,
        wf.validation.sharpe_retention_ratio
    );
    Ok(())
}
