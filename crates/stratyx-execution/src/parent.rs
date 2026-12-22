//! Institutional parent-order mandates and execution benchmark definitions.

use serde::{Deserialize, Serialize};
use stratyx_core::{AccountId, LotQty, PriceTicks, Side, StrategyId, SymbolId, UnixNanos};

/// Benchmark price convention against which agency execution quality is measured.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum ExecutionBenchmark {
    /// Arrival mid-price at parent-order release (`Implementation Shortfall`).
    ArrivalMid,
    /// Market Volume-Weighted Average Price over `[start_ns, end_ns]`.
    IntervalVwap,
    /// Market Time-Weighted Average Price over `[start_ns, end_ns]`.
    Twap,
    /// Closing auction print.
    Close,
    /// Participation-Weighted Price (`PWP`, VWAP over the horizon needed at target POV rate).
    ParticipationWeighted,
}

/// Parent institutional execution order sliced into child orders across venues and time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ParentOrder {
    /// Owning strategy or portfolio rebalance mandate identifier.
    pub strategy_id: StrategyId,
    /// Account identifier.
    pub account_id: AccountId,
    /// Traded symbol.
    pub symbol: SymbolId,
    /// Buy or Sell direction.
    pub side: Side,
    /// Total target quantity in lots (`> 0`).
    pub target_qty: LotQty,
    /// Decision timestamp (paper portfolio benchmark anchor).
    pub decision_ns: UnixNanos,
    /// Execution window start timestamp.
    pub start_ns: UnixNanos,
    /// Execution window horizon deadline.
    pub end_ns: UnixNanos,
    /// Optional hard worst-case limit price cap across all child slices.
    pub limit_cap: Option<PriceTicks>,
    /// Selected execution benchmark.
    pub benchmark: ExecutionBenchmark,
}
