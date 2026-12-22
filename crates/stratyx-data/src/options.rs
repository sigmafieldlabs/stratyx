//! Synchronous strike-by-expiry option chain snapshots and chronological timelines (`DA02`).

use serde::{Deserialize, Serialize};
use stratyx_core::{LotQty, OptionContractSpec, PriceTicks, SymbolId, UnixNanos};

/// Two-sided quote and implied-volatility state for one listed option strike.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct OptionQuote {
    /// Option symbol identifier.
    pub option_symbol: SymbolId,
    /// Contract strike, expiry, and right metadata.
    pub contract: OptionContractSpec,
    /// Best bid price in option ticks.
    pub bid: PriceTicks,
    /// Best ask price in option ticks.
    pub ask: PriceTicks,
    /// Resting bid quantity in option contracts.
    pub bid_qty: LotQty,
    /// Resting ask quantity in option contracts.
    pub ask_qty: LotQty,
    /// Optional exchange or feed mid implied volatility (annualized decimal, e.g. `0.22`).
    pub mark_iv: Option<f64>,
}

/// Synchronous option-chain snapshot paired with the exact simultaneous underlying mid-price.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct OptionChainSnapshot {
    /// Underlying instrument identifier.
    pub underlying: SymbolId,
    /// Snapshot timestamp in nanoseconds.
    pub timestamp_ns: UnixNanos,
    /// Simultaneous underlying mid-price in underlying ticks.
    pub underlying_mid_ticks: f64,
    /// Strike-expiry quotes included in this chain snapshot.
    pub quotes: Vec<OptionQuote>,
}

/// Chronological time-indexed series of [`OptionChainSnapshot`]s supporting look-ahead-safe queries.
#[derive(Debug, Clone, Default)]
pub struct OptionChainTimeline {
    snapshots: Vec<OptionChainSnapshot>,
}

impl OptionChainTimeline {
    /// Creates an empty [`OptionChainTimeline`].
    #[must_use]
    pub const fn new() -> Self {
        Self {
            snapshots: Vec::new(),
        }
    }

    /// Appends a snapshot and maintains chronological `timestamp_ns` ordering.
    pub fn push(&mut self, snapshot: OptionChainSnapshot) {
        self.snapshots.push(snapshot);
        self.snapshots.sort_by_key(|s| s.timestamp_ns);
    }

    /// Returns all snapshots in chronological order.
    #[must_use]
    pub fn as_slice(&self) -> &[OptionChainSnapshot] {
        &self.snapshots
    }

    /// Latest [`OptionChainSnapshot`] observed at or before `as_of_ns`.
    #[must_use]
    pub fn latest_at(&self, as_of_ns: UnixNanos) -> Option<&OptionChainSnapshot> {
        let upper = self
            .snapshots
            .partition_point(|s| s.timestamp_ns <= as_of_ns);
        if upper == 0 {
            None
        } else {
            Some(&self.snapshots[upper - 1])
        }
    }
}
