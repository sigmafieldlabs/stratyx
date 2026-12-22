//! Listed & crypto options surface market making (standalone SVI calibration, American BAW early
//! exercise, Black-76 Greeks, and `MMP`) plus `Uniswap v3` concentrated-liquidity AMM LP & CEX
//! perpetual delta-hedging.

use std::io::Write as _;

use stratyx::core::OptionRight;
use stratyx::prelude::*;
use stratyx::strategy::{
    OptionsChainQuoter, OptionsMmConfig, SviSmileSurface, UniswapV3LpHedgeController,
    american_baw_price, black76_price_and_greeks,
};

fn main() -> Result<()> {
    let spx = SymbolId::new("SPX")?;
    let chain_quotes = [
        (58_000.0, 0.215),
        (59_000.0, 0.190),
        (60_000.0, 0.175),
        (61_000.0, 0.168),
        (62_000.0, 0.172),
    ];
    let surface =
        SviSmileSurface::calibrate_from_chain(60_000.0, UnixNanos(0), 0.25, &chain_quotes)?;
    let atm_iv = surface
        .implied_vol(
            spx,
            PriceTicks(60_000),
            UnixNanos(7_884_000_000_000_000),
            OptionRight::Call,
        )
        .unwrap_or(0.175);
    let greeks = black76_price_and_greeks(OptionRight::Call, 600.0, 600.0, 0.25, atm_iv, 0.045);
    let amer_put = american_baw_price(OptionRight::Put, 600.0, 605.0, 0.25, atm_iv, 0.045, 0.012);

    let mut quoter = OptionsChainQuoter::new(
        OptionsMmConfig {
            min_half_spread_vol: 0.004,
            vega_skew_coeff: 0.0002,
            pin_risk_moneyness_band: 0.005,
            delta_hedge_band_lots: 5.0,
            mmp_max_delta_burst: 50.0,
        },
        0.045,
    );
    let mmp_active = quoter.record_option_fill_delta(12.5);

    // Uniswap v3 ETH/USDC active LP + CEX perpetual delta-hedger
    let mut pool = ConcentratedAmmPool::new(3_500.0, Bps(5), 10)?;
    pool.mint_range(80_500, 82_500, 250_000.0)?;
    let swap = pool.swap_exact_in(true, 10.0)?;

    let range = ConcentratedRange::new(3_200.0, 3_800.0, 150_000.0)?;
    let mut lp_ctrl = UniswapV3LpHedgeController::new(range, 3_500.0, 0.5, 0.10);
    let (perp_hedge, _recenter, _lvr) = lp_ctrl.on_spot_tick(3_540.0);

    let mut out = std::io::stdout().lock();
    writeln!(
        out,
        "SVI ATM IV={:.2}% | Call Delta={:.3} | American Put=${amer_put:.2} | MMP={mmp_active} | Uniswap v3 out={:.2} USDC | Perp hedge={perp_hedge:+.2} ETH",
        atm_iv * 100.0,
        greeks.delta,
        swap.amount_out
    )
    .map_err(|e| Error::invalid("stdout", e.to_string()))?;
    Ok(())
}
