use stratyx::prelude::*;
use stratyx::signals::fit_johansen_cointegration;

fn main() -> Result<()> {
    let univ = datasets::rates_credit_rv_universe()?;
    let flat = univ.close_prices();
    let n_rows = univ.n_periods() + 1;
    let mut sub = Vec::with_capacity(n_rows * 4);
    for r in 0..n_rows {
        for c in [1, 2, 3, 4] {
            sub.push(flat[r * 5 + c]);
        }
    }

    let joh = fit_johansen_cointegration(n_rows, 4, &sub, 1)?;
    let w = &joh.dominant_weights;
    println!(
        "rank_95={} | trace0={:.2} (crit95={:.2})",
        joh.cointegrating_rank_95, joh.trace_stats[0], joh.trace_crit_95[0]
    );
    println!(
        "weights: UST10Y={:.3} SOFR10Y={:.3} CDXIG={:.3} IGCORP={:.3}",
        w[0], w[1], w[2], w[3]
    );

    let bt = univ
        .backtest(StrategySpec::johansen_basket(60, 2.2, 0.4, 1.0)?)
        .benchmark("equal_weight")
        .build()?;
    println!("{bt}");
    bt.show()?;
    Ok(())
}
