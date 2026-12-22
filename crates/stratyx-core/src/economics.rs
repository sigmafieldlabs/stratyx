//! Order side, liquidity role, maker/taker fee-rebate schedules, and margin models.

use serde::{Deserialize, Serialize};

use crate::fixed::Bps;

/// Order or trade direction (`Buy` / `Sell`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum Side {
    /// Bid / buy direction (`+1` signed quantity sign).
    Buy,
    /// Ask / sell direction (`-1` signed quantity sign).
    Sell,
}

impl Side {
    /// Signed unit multiplier (`+1` for [`Side::Buy`], `-1` for [`Side::Sell`]).
    #[must_use]
    pub const fn sign(self) -> i64 {
        match self {
            Self::Buy => 1,
            Self::Sell => -1,
        }
    }

    /// Returns the opposite side.
    #[must_use]
    pub const fn opposite(self) -> Self {
        match self {
            Self::Buy => Self::Sell,
            Self::Sell => Self::Buy,
        }
    }
}

/// Execution liquidity classification determining maker-rebate vs. taker-fee treatment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum LiquidityRole {
    /// Resting passive order providing book liquidity.
    Maker,
    /// Crossing aggressive order removing book liquidity.
    Taker,
}

/// Venue fee and rebate schedule (negative [`Bps`] denotes an exchange rebate paid to trader).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct FeeSchedule {
    /// Proportional maker fee (negative for maker rebate, e.g. `-2.0 bps` -> `Bps(-20)`).
    pub maker_bps: Bps,
    /// Proportional taker fee (negative on inverted taker-rebate venues).
    pub taker_bps: Bps,
}

impl FeeSchedule {
    /// Evaluates proportional signed fee fraction for `role` (`< 0.0` indicates a net rebate).
    #[must_use]
    pub fn rate_for(self, role: LiquidityRole) -> f64 {
        match role {
            LiquidityRole::Maker => self.maker_bps.as_fraction(),
            LiquidityRole::Taker => self.taker_bps.as_fraction(),
        }
    }
}

/// Margin regime applied to an account or sub-account.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum MarginModelSpec {
    /// Fully cash-funded account (`100%` notional collateral, no leverage).
    Cash,
    /// Fixed initial and maintenance margin fractions (`Reg-T` or tiered futures/perps).
    Proportional {
        /// Initial margin requirement in tenths-of-bps (`50_000 = 50%`).
        initial_bps: Bps,
        /// Maintenance margin requirement in tenths-of-bps (`25_000 = 25%`).
        maintenance_bps: Bps,
    },
    /// Scenario-based portfolio / SPAN risk-array margining.
    PortfolioRisk {
        /// Worst-case shock horizon return cap in tenths-of-bps.
        shock_bps: Bps,
    },
}

#[cfg(test)]
mod tests {
    use rust_decimal::Decimal;

    use crate::{
        Bps, Clock, FeeSchedule, LiquidityRole, LotQty, PriceTicks, Result, Side, SimClock,
        SymbolId, TickLadder, TickRule, TickScale, UnixNanos,
    };

    #[test]
    fn symbol_id_packs_and_preserves_lexicographic_order() -> Result<()> {
        let aapl = SymbolId::new("AAPL")?;
        let btc = SymbolId::new("BTCUSDT")?;
        assert!(aapl < btc);
        assert_eq!(aapl.to_string(), "AAPL");
        assert_eq!(btc.to_string(), "BTCUSDT");
        assert!(SymbolId::new("").is_err());
        assert!(SymbolId::new("TOO_LONG_9").is_err());
        Ok(())
    }

    #[test]
    fn tick_scale_and_piecewise_ladder_validate_cleanly() -> Result<()> {
        let scale = TickScale::new(Decimal::new(1, 2), Decimal::ONE, Decimal::ONE)?;
        let notional = scale.notional_decimal(PriceTicks(15_025), LotQty(100));
        assert_eq!(notional, Decimal::new(1_502_500, 2));

        let ladder = TickLadder::new(vec![
            TickRule {
                lower_bound_ticks: PriceTicks(0),
                step_ticks: 1,
            },
            TickRule {
                lower_bound_ticks: PriceTicks(10_000),
                step_ticks: 5,
            },
        ])?;
        assert!(ladder.is_valid_tick(PriceTicks(9_999)));
        assert!(!ladder.is_valid_tick(PriceTicks(10_002)));
        assert!(ladder.is_valid_tick(PriceTicks(10_005)));
        Ok(())
    }

    #[test]
    fn sim_clock_and_fee_schedule_conventions_hold() {
        let mut clock = SimClock::new(UnixNanos(100));
        clock.advance_to(UnixNanos(50));
        assert_eq!(clock.now_ns(), UnixNanos(100));
        clock.advance_to(UnixNanos(250));
        assert_eq!(clock.now_ns(), UnixNanos(250));

        let fees = FeeSchedule {
            maker_bps: Bps(-20),
            taker_bps: Bps(30),
        };
        assert!(fees.rate_for(LiquidityRole::Maker) < 0.0);
        assert!(fees.rate_for(LiquidityRole::Taker) > 0.0);
        assert_eq!(Side::Buy.opposite(), Side::Sell);
        assert_eq!(Side::Sell.sign(), -1);
    }
}
