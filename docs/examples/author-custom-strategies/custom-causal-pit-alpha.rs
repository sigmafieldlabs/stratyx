use stratyx::prelude::*;

fn main() -> Result<()> {
    let univ = datasets::multi_asset_universe()?;

    let bt = univ
        .backtest_custom("CausalPitMomentum", |ctx| {
            let n = ctx.n_assets();
            let t = ctx.period_index();
            if t < 20 {
                return vec![1.0 / (n as f64); n];
            }
            let hist = ctx.price_history();
            let closes = ctx.close_prices();
            let mut scores = Vec::with_capacity(n);
            for (i, &sym) in ctx.symbols().iter().enumerate() {
                let px = closes[i];
                let prev = hist[(t - 20) * n + i];
                let mom = (px - prev) / prev;
                let eps = ctx.fundamental(sym, "eps").unwrap_or(1.5);
                scores.push((eps * (1.0 + 2.0 * mom)).max(0.05));
            }
            let tot = scores.iter().sum::<f64>();
            scores.into_iter().map(|s| s / tot).collect()
        })?
        .benchmark("SPY")
        .build()?;

    println!("{bt}");
    bt.show()?;
    println!(
        "sharpe={:.2} | final_equity=${:.2}",
        bt.results.annualized_sharpe, bt.results.final_equity
    );
    Ok(())
}
