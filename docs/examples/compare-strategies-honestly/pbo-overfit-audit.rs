use stratyx::prelude::*;

fn main() -> Result<()> {
    let univ = datasets::rates_credit_rv_universe()?;
    let mut owned = Vec::new();
    for lb in [3, 5, 8, 12, 18, 25] {
        owned.push((
            format!("Sweep {lb}d"),
            StrategySpec::trend_carry().lookback_bars(lb).build()?,
        ));
    }
    let refs: Vec<(&str, StrategySpec)> =
        owned.iter().map(|(n, s)| (n.as_str(), s.clone())).collect();

    let cmp = univ.compare(&refs)?;
    println!("{cmp}");
    cmp.show()?;

    if let Some(cscv) = &cmp.cscv_pbo {
        println!(
            "pbo={:.1}% | oos_rank={:.3} | splits={}",
            cscv.pbo * 100.0,
            cscv.mean_oos_relative_rank,
            cscv.combinations_evaluated
        );
    }
    Ok(())
}
