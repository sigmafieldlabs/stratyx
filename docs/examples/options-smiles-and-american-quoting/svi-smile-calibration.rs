use stratyx::core::OptionRight;
use stratyx::prelude::*;
use stratyx::strategy::SviSmileSurface;

fn main() -> Result<()> {
    let quotes = [
        (17_000.0, 0.295),
        (17_750.0, 0.260),
        (18_500.0, 0.235),
        (19_250.0, 0.224),
        (20_000.0, 0.228),
    ];
    let sym = SymbolId::new("OPT")?;
    let svi = SviSmileSurface::calibrate_from_chain(
        18_500.0,
        UnixNanos(0),
        1.0,
        &quotes,
    )?;
    let exp_ns = UnixNanos((1.0 * 365.25 * 86_400.0 * 1e9) as u64);

    for (k_ticks, obs_iv) in quotes {
        let fit_iv = svi
            .implied_vol(
                sym,
                PriceTicks(k_ticks as i64),
                exp_ns,
                OptionRight::Call,
            )
            .unwrap_or(0.0);
        let strike_usd = k_ticks / 100.0;
        let err_bps = (fit_iv - obs_iv) * 10_000.0;
        println!(
            "Strike ${strike_usd:.2}: market {:.2}% \
             | SVI {:.2}% | diff {err_bps:+.1} bps",
            obs_iv * 100.0,
            fit_iv * 100.0
        );
    }
    Ok(())
}
