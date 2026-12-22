//! Multi-asset instrument specifications spanning Spot, Equities, Futures, FX, Rates, Credit,
//! Single & Multi-Leg Options, Crypto Perpetuals, and DeFi Concentrated-Liquidity AMM Pools.

use serde::{Deserialize, Serialize};

use crate::economics::Side;
use crate::error::{Error, Result};
use crate::fixed::{Bps, PriceTicks, TickLadder, TickScale};
use crate::ids::{SymbolId, VenueId};
use crate::time::UnixNanos;

/// High-level asset class taxonomy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum AssetClass {
    /// Cash equities and exchange-traded funds.
    Equity,
    /// Spot commodities or digital assets.
    Spot,
    /// Listed dated futures contracts.
    Future,
    /// Foreign-exchange spot, forward, or NDF instruments.
    Fx,
    /// Fixed-income bonds, bills, or interest-rate swaps.
    Rates,
    /// Credit protection or corporate spread instruments.
    Credit,
    /// Single-leg listed or OTC option contracts.
    Option,
    /// Atomic multi-leg option combination traded on a complex order book (`COB`).
    MultiLegOption,
    /// Linear or inverse crypto perpetual swap with periodic funding.
    CryptoPerpetual,
    /// On-chain automated market maker (`AMM`) liquidity pool.
    DeFiAmmPool,
}

/// Option payoff right (`Call` or `Put`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum OptionRight {
    /// Right to buy the underlying at strike.
    Call,
    /// Right to sell the underlying at strike.
    Put,
}

/// Exercise and settlement convention for derivatives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum SettlementStyle {
    /// European exercise, cash settled.
    EuropeanCash,
    /// European exercise, physically delivered.
    EuropeanPhysical,
    /// American early exercise, physically delivered.
    AmericanPhysical,
    /// American early exercise, cash settled.
    AmericanCash,
}

/// Specification for a single option contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct OptionContractSpec {
    /// Underlying spot, index, or future [`SymbolId`].
    pub underlying: SymbolId,
    /// Strike expressed in underlying [`PriceTicks`].
    pub strike_ticks: PriceTicks,
    /// Expiration timestamp in UNIX nanoseconds.
    pub expiry_ns: UnixNanos,
    /// Call or Put payoff right.
    pub right: OptionRight,
    /// Exercise and settlement style.
    pub settlement: SettlementStyle,
}

/// Single constituent leg inside an atomic [`MultiLegOptionSpec`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct OptionLeg {
    /// Constituent option symbol.
    pub leg_symbol: SymbolId,
    /// Direction of this leg when buying one unit of the combo.
    pub side: Side,
    /// Positive integer leg ratio (`1` for verticals/condors, `2` for `1x2` butterflies/ratios).
    pub ratio: u16,
}

/// Multi-leg option combination (`Vertical`, `Straddle`, `IronCondor`, `Butterfly`, `RiskReversal`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct MultiLegOptionSpec {
    /// Underlying asset shared across the structure.
    pub underlying: SymbolId,
    /// Atomic legs (between 2 and 8 legs).
    pub legs: Vec<OptionLeg>,
}

impl MultiLegOptionSpec {
    /// Validates and constructs a [`MultiLegOptionSpec`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if leg count is outside `2..=8` or any leg ratio is `0`.
    pub fn new(underlying: SymbolId, legs: Vec<OptionLeg>) -> Result<Self> {
        if !(2..=8).contains(&legs.len()) {
            return Err(Error::invalid(
                "multi_leg_option.legs",
                "combo must contain between 2 and 8 legs",
            ));
        }
        if legs.iter().any(|leg| leg.ratio == 0) {
            return Err(Error::invalid(
                "multi_leg_option.ratio",
                "every leg ratio must be >= 1",
            ));
        }
        Ok(Self { underlying, legs })
    }
}

/// Linear or inverse perpetual swap specification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CryptoPerpetualSpec {
    /// Underlying spot index symbol.
    pub index_symbol: SymbolId,
    /// `true` for inverse coin-margined contracts; `false` for linear quote-margined contracts.
    pub is_inverse: bool,
    /// Funding settlement interval in nanoseconds (for example `8 * 3600 * 1e9`).
    pub funding_interval_ns: u64,
    /// Maintenance margin requirement in tenths-of-bps.
    pub maintenance_margin_bps: Bps,
}

/// Invariant curve family for decentralized AMM pools.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum AmmCurveKind {
    /// Constant-product $x \cdot y = k$ (`Uniswap v2`).
    ConstantProductV2,
    /// Concentrated liquidity across discrete tick ranges (`Uniswap v3`).
    ConcentratedLiquidityV3,
    /// Concentrated liquidity with programmable pool hooks (`Uniswap v4`).
    HookedConcentratedV4,
}

/// On-chain Automated Market Maker pool specification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct AmmPoolSpec {
    /// Base token symbol (`token0`).
    pub token0: SymbolId,
    /// Quote token symbol (`token1`).
    pub token1: SymbolId,
    /// Curve invariant kind.
    pub curve: AmmCurveKind,
    /// Swap fee tier in tenths-of-bps (`300 = 30.0 bps = 0.30%`).
    pub swap_fee_bps: Bps,
    /// Discrete tick spacing (`1`, `10`, `60`, `200`).
    pub tick_spacing: i32,
}

/// Complete canonical instrument definition registered in the engine catalog.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct InstrumentSpec {
    /// Instrument symbol identifier.
    pub symbol: SymbolId,
    /// Primary venue identifier.
    pub venue: VenueId,
    /// Asset class classification.
    pub asset_class: AssetClass,
    /// Exact decimal tick, lot, and contract-multiplier scaling.
    pub scale: TickScale,
    /// Dynamic piecewise tick-size ladder.
    pub tick_ladder: TickLadder,
    /// Optional single-option contract metadata.
    pub option: Option<OptionContractSpec>,
    /// Optional multi-leg option combo metadata.
    pub multi_leg: Option<MultiLegOptionSpec>,
    /// Optional perpetual swap metadata.
    pub perpetual: Option<CryptoPerpetualSpec>,
    /// Optional on-chain AMM pool metadata.
    pub amm_pool: Option<AmmPoolSpec>,
}
