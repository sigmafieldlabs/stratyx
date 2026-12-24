use stratyx::analytics::PortfolioRiskMetrics;
use stratyx::prelude::*;

fn main() -> Result<()> {
    let universe = datasets::multi_asset_universe()?;
    let strategy = StrategySpec::kalman_pairs()
        .thresholds(1.75, 0.35, 4.0)
        .gross_leverage(1.0)
        .build()?;
    let bt = universe.backtest(strategy).benchmark("SPY").build()?;
    bt.show()?;

    let m = PortfolioRiskMetrics::from_returns(
        &bt.results.net_returns,
        252.0,
        0.0,
    )?;
    println!(
        "CAGR={:.2}% Vol={:.2}% MaxDD={:.2}%",
        m.annualized_return * 100.0,
        m.annualized_volatility * 100.0,
        m.max_drawdown_pct,
    );
    println!(
        "Sharpe={:.2} Sortino={:.2} Calmar={:.2} \
         Omega={:.2} ProfitFactor={:.2}",
        m.sharpe_ratio,
        m.sortino_ratio,
        m.calmar_ratio,
        m.omega_ratio,
        m.profit_factor,
    );
    println!(
        "WinRate={:.1}% Skew={:.3} ExKurt={:.3} TailRatio={:.2}",
        m.win_rate * 100.0,
        m.skewness,
        m.excess_kurtosis,
        m.tail_ratio,
    );
    println!(
        "Hist95: VaR={:.2}% CVaR={:.2}%",
        m.historical_var_95 * 100.0,
        m.historical_cvar_95 * 100.0,
    );
    println!(
        "Tail99: VaR={:.2}% CVaR={:.2}% CF-VaR={:.2}%",
        m.historical_var_99 * 100.0,
        m.historical_cvar_99 * 100.0,
        m.cornish_fisher_var_99 * 100.0,
    );
    Ok(())
}
