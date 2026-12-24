use stratyx::core::OptionRight;
use stratyx::prelude::*;
use stratyx::strategy::SviSmileSurface;

fn main() -> Result<()> {
    let universe = datasets::multi_asset_universe()?;
    let growth_w = [0.22_f64, 0.20, 0.14, 0.22, 0.22];
    let defensive_w = [0.18_f64, 0.12, 0.34, 0.26, 0.10];
    let mut weights = Vec::with_capacity(universe.n_periods() * 5);
    for t in 0..universe.n_periods() {
        let row = if (t / 63) % 2 == 0 {
            &growth_w
        } else {
            &defensive_w
        };
        weights.extend_from_slice(row);
    }

    let bt = universe
        .backtest_weights("External CVaR Targets", weights)?
        .benchmark("SPY")
        .build()?;
    bt.show()?;
    println!(
        "Target-Weight Bridge: equity=${:.2} sharpe={:.2} \
         max_dd={:.2}% cost=${:.2}",
        bt.results.final_equity,
        bt.results.annualized_sharpe,
        bt.results.max_drawdown_pct,
        bt.results.total_cost_cash,
    );

    let quotes = [
        (17_000.0, 0.268),
        (17_750.0, 0.236),
        (18_500.0, 0.212),
        (19_250.0, 0.201),
        (20_000.0, 0.198),
    ];
    let strikes = [17_500.0_f64, 18_500.0, 19_500.0];
    let sym = SymbolId::new("OPT")?;
    let svi = SviSmileSurface::calibrate_from_chain(
        18_500.0,
        UnixNanos(0),
        0.25,
        &quotes,
    )?;
    let exp_ns = UnixNanos((0.25 * 365.25 * 86_400.0 * 1e9) as u64);
    let svi_parts: Vec<String> = strikes
        .iter()
        .map(|&k| {
            let strike_px = PriceTicks(k as i64);
            let iv = svi
                .implied_vol(sym, strike_px, exp_ns, OptionRight::Call)
                .unwrap_or(0.0);
            format!("K=${:.0}->IV={:.2}%", k / 100.0, iv * 100.0)
        })
        .collect();
    println!("SVI Vol-Surface Bridge: {}", svi_parts.join(" "));
    Ok(())
}
