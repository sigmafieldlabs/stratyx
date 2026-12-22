//! Fixed-point tick, lot, basis-point, and dynamic tick-ladder primitives.

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

/// Signed integer price expressed in minimum instrument price increments (`ticks`).
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PriceTicks(pub i64);

impl PriceTicks {
    /// Zero ticks constant.
    pub const ZERO: Self = Self(0);

    /// Checked addition of two tick values.
    ///
    /// # Errors
    ///
    /// Returns [`Error::ArithmeticOverflow`] on 64-bit signed overflow.
    pub fn checked_add(self, rhs: Self) -> Result<Self> {
        self.0
            .checked_add(rhs.0)
            .map(Self)
            .ok_or(Error::ArithmeticOverflow {
                context: "PriceTicks::checked_add",
            })
    }

    /// Checked subtraction of two tick values.
    ///
    /// # Errors
    ///
    /// Returns [`Error::ArithmeticOverflow`] on 64-bit signed overflow.
    pub fn checked_sub(self, rhs: Self) -> Result<Self> {
        self.0
            .checked_sub(rhs.0)
            .map(Self)
            .ok_or(Error::ArithmeticOverflow {
                context: "PriceTicks::checked_sub",
            })
    }
}

/// Signed integer quantity expressed in minimum instrument size increments (`lots`).
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct LotQty(pub i64);

impl LotQty {
    /// Zero quantity constant.
    pub const ZERO: Self = Self(0);

    /// Checked addition of two lot quantities.
    ///
    /// # Errors
    ///
    /// Returns [`Error::ArithmeticOverflow`] on 64-bit signed overflow.
    pub fn checked_add(self, rhs: Self) -> Result<Self> {
        self.0
            .checked_add(rhs.0)
            .map(Self)
            .ok_or(Error::ArithmeticOverflow {
                context: "LotQty::checked_add",
            })
    }

    /// Checked subtraction of two lot quantities.
    ///
    /// # Errors
    ///
    /// Returns [`Error::ArithmeticOverflow`] on 64-bit signed overflow.
    pub fn checked_sub(self, rhs: Self) -> Result<Self> {
        self.0
            .checked_sub(rhs.0)
            .map(Self)
            .ok_or(Error::ArithmeticOverflow {
                context: "LotQty::checked_sub",
            })
    }
}

/// Signed fee, spread, or collar threshold in tenths of a basis point (`10 = 1.0 bps`).
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Bps(pub i32);

impl Bps {
    /// Constructs a [`Bps`] value from whole basis points (`1 bps = 10` tenths-of-bps).
    #[must_use]
    pub const fn from_whole_bps(bps: i32) -> Self {
        Self(bps.saturating_mul(10))
    }

    /// Converts the value to a dimensionless decimal fraction (`1.0 bps -> 0.0001`).
    #[must_use]
    pub fn as_fraction(self) -> f64 {
        f64::from(self.0) * 1e-5
    }
}

/// Exact decimal scaling specification mapping [`PriceTicks`] and [`LotQty`] to human units.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct TickScale {
    /// Exact minimum price increment (for example `0.01` USD or `0.5` index points).
    pub tick_size: Decimal,
    /// Exact minimum quantity increment (for example `1` share or `0.001` BTC).
    pub lot_size: Decimal,
    /// Contract value multiplier per unit quantity (`1` for spot, `50` for E-mini S&P 500).
    pub contract_multiplier: Decimal,
}

impl TickScale {
    /// Validates and constructs a [`TickScale`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if any increment or multiplier is non-positive.
    pub fn new(
        tick_size: Decimal,
        lot_size: Decimal,
        contract_multiplier: Decimal,
    ) -> Result<Self> {
        if tick_size <= Decimal::ZERO {
            return Err(Error::invalid(
                "tick_scale.tick_size",
                "must be strictly positive",
            ));
        }
        if lot_size <= Decimal::ZERO {
            return Err(Error::invalid(
                "tick_scale.lot_size",
                "must be strictly positive",
            ));
        }
        if contract_multiplier <= Decimal::ZERO {
            return Err(Error::invalid(
                "tick_scale.contract_multiplier",
                "must be strictly positive",
            ));
        }
        Ok(Self {
            tick_size,
            lot_size,
            contract_multiplier,
        })
    }

    /// Converts [`PriceTicks`] into an exact [`Decimal`] quote price.
    #[must_use]
    pub fn ticks_to_decimal(&self, ticks: PriceTicks) -> Decimal {
        Decimal::from(ticks.0) * self.tick_size
    }

    /// Converts [`LotQty`] into an exact [`Decimal`] instrument quantity.
    #[must_use]
    pub fn lots_to_decimal(&self, lots: LotQty) -> Decimal {
        Decimal::from(lots.0) * self.lot_size
    }

    /// Computes exact quote-currency notional for `(ticks, lots)`.
    #[must_use]
    pub fn notional_decimal(&self, ticks: PriceTicks, lots: LotQty) -> Decimal {
        self.ticks_to_decimal(ticks) * self.lots_to_decimal(lots) * self.contract_multiplier
    }

    /// Convenience constructor for standard decimal price ticks (`10^-price_decimals`), unit lots,
    /// and unit contract multiplier.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `price_decimals > 12`.
    pub fn standard_decimals(price_decimals: u32) -> Result<Self> {
        if price_decimals > 12 {
            return Err(Error::invalid(
                "tick_scale.price_decimals",
                "price_decimals must be <= 12",
            ));
        }
        Self::new(Decimal::new(1, price_decimals), Decimal::ONE, Decimal::ONE)
    }

    /// Fractional decimal places of `tick_size` (`2` for `$0.01`, `4` for `$0.0001`).
    #[must_use]
    pub const fn decimals(&self) -> u32 {
        self.tick_size.scale()
    }

    /// Converts [`PriceTicks`] into an `f64` quote price for display, JSON wire serialization, or
    /// floating-point ledger cashflows.
    #[must_use]
    pub fn ticks_to_price_f64(&self, ticks: PriceTicks) -> f64 {
        use rust_decimal::prelude::ToPrimitive;
        self.ticks_to_decimal(ticks).to_f64().unwrap_or(0.0)
    }

    /// Quantizes a finite non-negative `f64` price to the nearest integer [`PriceTicks`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `price` is non-finite or negative.
    pub fn price_f64_to_ticks_nearest(&self, price: f64) -> Result<PriceTicks> {
        use rust_decimal::prelude::ToPrimitive;
        if !(price.is_finite() && price >= 0.0) {
            return Err(Error::invalid(
                "tick_scale.price",
                "price must be finite and >= 0",
            ));
        }
        let step = self.tick_size.to_f64().unwrap_or(0.01).max(1e-12);
        Ok(PriceTicks((price / step).round() as i64))
    }
}

/// Piecewise price threshold rule inside a [`TickLadder`] (Reg NMS / MiFID II / HKEX / Crypto).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct TickRule {
    /// Inclusive lower bound in base [`PriceTicks`] where this step multiple applies.
    pub lower_bound_ticks: PriceTicks,
    /// Required integer multiple of base [`PriceTicks`] inside this band (`>= 1`).
    pub step_ticks: i64,
}

/// Dynamic piecewise tick-size ladder enforcing venue tick-band compliance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct TickLadder {
    rules: Vec<TickRule>,
}

impl TickLadder {
    /// Uniform 1-tick ladder valid across all prices.
    #[must_use]
    pub fn uniform() -> Self {
        Self {
            rules: vec![TickRule {
                lower_bound_ticks: PriceTicks(i64::MIN),
                step_ticks: 1,
            }],
        }
    }

    /// Constructs a validated piecewise [`TickLadder`] sorted by strictly increasing lower bounds.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `rules` is empty, unsorted, or has `step_ticks <= 0`.
    pub fn new(rules: Vec<TickRule>) -> Result<Self> {
        if rules.is_empty() {
            return Err(Error::invalid(
                "tick_ladder.rules",
                "must contain at least one rule",
            ));
        }
        for (idx, rule) in rules.iter().enumerate() {
            if rule.step_ticks <= 0 {
                return Err(Error::invalid(
                    "tick_ladder.step_ticks",
                    "step_ticks must be >= 1",
                ));
            }
            if idx > 0 && rule.lower_bound_ticks <= rules[idx - 1].lower_bound_ticks {
                return Err(Error::invalid(
                    "tick_ladder.lower_bound_ticks",
                    "rules must be strictly increasing by lower_bound_ticks",
                ));
            }
        }
        Ok(Self { rules })
    }

    /// Returns the active tick step multiple at `price` and whether `price` sits on a valid grid.
    #[must_use]
    pub fn is_valid_tick(&self, price: PriceTicks) -> bool {
        let step = self.step_at(price);
        price.0.rem_euclid(step) == 0
    }

    /// Resolves the required integer tick step at `price`.
    #[must_use]
    pub fn step_at(&self, price: PriceTicks) -> i64 {
        let mut active = self.rules[0].step_ticks;
        for rule in &self.rules {
            if price >= rule.lower_bound_ticks {
                active = rule.step_ticks;
            } else {
                break;
            }
        }
        active
    }
}
