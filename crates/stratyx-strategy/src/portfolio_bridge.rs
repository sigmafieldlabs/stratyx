//! Decoupled target-portfolio bridge enabling `Finalytics` optimizers to emit execution mandates.

use serde::{Deserialize, Serialize};
use stratyx_core::{SymbolId, UnixNanos};

/// Target weight or share quantity emitted by an upstream portfolio construction engine.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct TargetAllocation {
    /// Instrument symbol.
    pub symbol: SymbolId,
    /// Target portfolio weight (`-1.0..=1.0`, or levered gross weight).
    pub target_weight: f64,
}

/// Trait implemented by factor strategies or `Finalytics` conic CVaR/Barra portfolio optimizers.
pub trait PortfolioTargetSource {
    /// Produces target portfolio weights effective at `as_of_ns`.
    fn target_allocations(&self, as_of_ns: UnixNanos) -> Vec<TargetAllocation>;
}

#[cfg(test)]
mod tests {
    use stratyx_core::Result;

    use crate::{AsQuoteEngine, AsQuoteParams};

    #[test]
    fn avellaneda_stoikov_skews_quotes_down_when_long_inventory() -> Result<()> {
        let engine = AsQuoteEngine::new(AsQuoteParams {
            risk_aversion_gamma: 0.1,
            volatility_ticks_per_sqrt_sec: 2.0,
            intensity_kappa: 1.5,
            horizon_sec: 10.0,
            toxicity_multiplier: 1.0,
        })?;
        let neutral = engine.quote(10_000.0, 0.0);
        let long_inv = engine.quote(10_000.0, 50.0);
        assert!(neutral.ask_ticks > neutral.bid_ticks);
        assert!(long_inv.bid_ticks < neutral.bid_ticks);
        assert!(long_inv.ask_ticks < neutral.ask_ticks);
        Ok(())
    }
}
