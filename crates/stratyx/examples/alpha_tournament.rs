//! Multi-asset + Point-in-Time (`PIT`) fundamental strategy tournament (`DSR` & `CSCV / PBO`) and
//! zero-lookahead Out-of-Sample Walk-Forward validation.

use std::io::Write as _;

use stratyx::prelude::*;
use stratyx::sim::ValidationSplitMode;
use stratyx::strategy::ModularStrategyPipeline;

fn main() -> Result<()> {
    let universe = datasets::multi_asset_universe()?;

    let kalman = StrategySpec::kalman_pairs()
        .thresholds(1.6, 0.35, 4.0)
        .build()?;
    let tsmom = StrategySpec::trend_carry()
        .lookback_bars(20)
        .carry_weight(0.25)
        .build()?;
    let backtest = universe.backtest(tsmom.clone()).benchmark("SPY").build()?;
    let pit_eps = StrategySpec::pit_factor("eps", 0.25, 1.0)?;
    let pipeline = StrategySpec::modular_pipeline(15, ModularStrategyPipeline::default())?;

    let tournament = universe.compare(&[
        ("Kalman Dynamic Pairs", kalman.clone()),
        ("TSMOM + Carry", tsmom.clone()),
        ("PIT EPS Factor L/S", pit_eps),
        ("5-Stage Pipeline", pipeline),
    ])?;

    let wf = universe.walk_forward(
        ValidationSplitMode::RollingWalkForward {
            train_periods: 252,
            test_periods: 126,
        },
        &[("Kalman Pairs", kalman), ("TSMOM + Carry", tsmom)],
    )?;

    let mut out = std::io::stdout().lock();
    writeln!(out, "{backtest}").map_err(|e| Error::invalid("stdout", e.to_string()))?;
    writeln!(out, "{tournament}").map_err(|e| Error::invalid("stdout", e.to_string()))?;
    writeln!(out, "{wf}").map_err(|e| Error::invalid("stdout", e.to_string()))?;
    Ok(())
}
