//! Agency optimal execution frontier (`TWAP`, `VWAP`, `Almgren-Chriss`, `Obizhaeva-Wang`),
//! coupled Multi-Asset Cross-Impact Matrix Almgren-Chriss basket hedging, and Hybrid Dark/Lit SOR.

use std::io::Write as _;

use stratyx::execution::{HybridSorConfig, MultiAssetAcSpec};
use stratyx::prelude::*;

fn main() -> Result<()> {
    // 1. Single-asset 50,000-share parent mandate execution comparison
    let mandate = OrderMandate::buy("AAPL", 50_000.0)
        .horizon(30.0, 10)
        .arrival_price(185.00)
        .volatility_per_min(0.14)
        .impact(2.5e-5, 5.0e-6)
        .build()?;

    let frontier = mandate.compare(&[
        ExecMethod::Twap,
        ExecMethod::Vwap {
            u_shape_curvature: 1.2,
        },
        ExecMethod::AlmgrenChriss {
            risk_aversion_lambda: 1e-4,
            alpha_drift: 0.0,
        },
        ExecMethod::ObizhaevaWang {
            resilience_rho: 0.15,
        },
    ])?;

    // 2. Coupled 2-asset cross-impact basket: liquidate 10,000 illiquid NVDA while dynamically cross-hedging with SPY!
    let basket = OrderMandate::solve_basket(
        &["NVDA", "SPY"],
        &MultiAssetAcSpec {
            initial_quantities: vec![10_000.0, 0.0],
            horizon_sec: 1_800.0,
            steps: 10,
            risk_aversion: 1e-4,
            temp_impact_matrix: vec![0.045, 0.0, 0.0, 0.0005],
            covariance_matrix: vec![0.040, 0.035, 0.035, 0.038],
            perm_impact_matrix: None,
        },
    )?;

    // 3. Multi-venue Dark + Inverted + Lit Smart Order Router
    let slices = SmartOrderRouter::route_hybrid(
        Side::Buy,
        LotQty(500),
        &[
            VenueQuoteSnapshot {
                venue: VenueId(1),
                executable_price: PriceTicks(18_501),
                available_qty: LotQty(200),
                fees: FeeSchedule {
                    maker_bps: Bps(0),
                    taker_bps: Bps(10),
                },
                is_dark_midpoint: true,
            },
            VenueQuoteSnapshot {
                venue: VenueId(2),
                executable_price: PriceTicks(18_505),
                available_qty: LotQty(600),
                fees: FeeSchedule {
                    maker_bps: Bps(-20),
                    taker_bps: Bps(30),
                },
                is_dark_midpoint: false,
            },
        ],
        &HybridSorConfig::default(),
    );

    let mut out = std::io::stdout().lock();
    writeln!(out, "{frontier}").map_err(|e| Error::invalid("stdout", e.to_string()))?;
    writeln!(out, "{basket}").map_err(|e| Error::invalid("stdout", e.to_string()))?;
    writeln!(out, "Routed child slices across {} venues", slices.len())
        .map_err(|e| Error::invalid("stdout", e.to_string()))?;
    Ok(())
}
