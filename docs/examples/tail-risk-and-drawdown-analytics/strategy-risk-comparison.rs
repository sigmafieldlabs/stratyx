use stratyx::analytics::PortfolioRiskMetrics;
use stratyx::prelude::*;

fn main() -> Result<()> {
    let universe = datasets::multi_asset_universe()?;
    let candidates = [
        (
            "Kalman Pairs",
            StrategySpec::kalman_pairs()
                .thresholds(1.75, 0.35, 4.0)
                .gross_leverage(1.0)
                .build()?,
        ),
        (
            "TSMOM + Carry",
            StrategySpec::trend_carry()
                .lookback_bars(5)
                .carry_weight(0.25)
                .target_annual_vol(0.12)
                .build()?,
        ),
        (
            "PIT EPS Factor",
            StrategySpec::pit_factor("eps", 0.25, 1.0)?,
        ),
    ];

    for (label, spec) in candidates {
        let bt = universe.backtest(spec).build()?;
        let m = PortfolioRiskMetrics::from_returns(
            &bt.results.net_returns,
            252.0,
            0.0,
        )?;
        println!(
            "{label:<14} Sortino={:5.2} Calmar={:5.2} Omega={:4.2} \
             CVaR99={:4.2}% CF99={:4.2}% DD={:5.2}%",
            m.sortino_ratio,
            m.calmar_ratio,
            m.omega_ratio,
            m.historical_cvar_99 * 100.0,
            m.cornish_fisher_var_99 * 100.0,
            m.max_drawdown_pct,
        );
    }
    Ok(())
}
