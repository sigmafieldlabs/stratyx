use stratyx::prelude::*;

fn main() -> Result<()> {
    let univ = datasets::multi_asset_macro_futures_universe()?;
    let bt = univ
        .backtest(
            StrategySpec::trend_carry()
                .lookback_bars(20)
                .carry_weight(0.30)
                .target_annual_vol(0.12)
                .build()?,
        )
        .benchmark("equal_weight")
        .build()?;
    println!("{bt}");
    bt.show()?;
    println!(
        "equity=${:.2} | sharpe={:.2} | max_dd={:.2}%",
        bt.results.final_equity,
        bt.results.annualized_sharpe,
        bt.results.max_drawdown_pct
    );
    Ok(())
}
