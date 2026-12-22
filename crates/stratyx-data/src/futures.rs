//! Continuous futures roll stitchers (`BackwardPanama`, `Ratio`, `Unadjusted`, `DA02`).

use serde::{Deserialize, Serialize};
use stratyx_core::{Error, Result, SymbolId, UnixNanos};

/// Historical price-adjustment convention applied across dated futures contract rolls.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum RollMethod {
    /// Additive backward Panama canal adjustment preserving point PnL changes (`F_adj = F + sum_gaps`).
    BackwardPanama,
    /// Multiplicative ratio adjustment preserving percentage returns and strictly positive prices.
    Ratio,
    /// Raw unadjusted splice (required when computing exact physical contract margin/notional).
    Unadjusted,
}

/// Specification for constructing a continuous front- or $n$th-nearby futures series.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ContinuousContractSpec {
    /// Synthetic root symbol (for example `"ES_CONT"`).
    pub root_symbol: SymbolId,
    /// `1` for front-month, `2` for second-nearby, etc.
    pub rank: u8,
    /// Calendar days prior to expiry when the active contract rolls into the deferred month.
    pub roll_days_before_expiry: u16,
    /// Historical price-stitching rule.
    pub method: RollMethod,
}

/// Single observation of an active dated futures contract along with optional deferred-contract close
/// on scheduled roll dates.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct DatedFuturesBar {
    /// Active dated contract symbol (for example `"ESH6"`, `"ESM6"`).
    pub contract_symbol: SymbolId,
    /// Bar close timestamp.
    pub timestamp_ns: UnixNanos,
    /// Raw unadjusted close price of the active contract.
    pub raw_close: f64,
    /// When rolling at the end of this bar into the next contract, holds `(next_contract, next_close_at_roll)`.
    pub roll_to_next: Option<(SymbolId, f64)>,
}

/// Recorded contract-roll splice audit metadata.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct RollEvent {
    /// Roll execution timestamp.
    pub timestamp_ns: UnixNanos,
    /// Expiring front contract.
    pub from_contract: SymbolId,
    /// Newly active deferred contract.
    pub to_contract: SymbolId,
    /// Raw basis jump `deferred_close - expiring_close` at roll time.
    pub basis_jump: f64,
}

/// Continuous futures series pairing back-adjusted signal prices with raw marginable prices.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct StitchedFuturesSeries {
    /// Timestamps of each observation.
    pub timestamps_ns: Vec<UnixNanos>,
    /// Continuous stitched price series (`BackwardPanama`, `Ratio`, or `Unadjusted`).
    pub adjusted_closes: Vec<f64>,
    /// Underlying raw traded contract prices for exact exchange notional/margin calculations.
    pub raw_closes: Vec<f64>,
    /// Active dated contract symbol at each bar.
    pub active_contracts: Vec<SymbolId>,
    /// Chronological audit trail of contract rolls applied.
    pub roll_events: Vec<RollEvent>,
}

/// Stitches chronological [`DatedFuturesBar`] segments into a look-ahead-consistent backward-adjusted
/// [`StitchedFuturesSeries`].
///
/// # Errors
///
/// Returns [`Error::Validation`] if `bars` is empty, timestamps are non-monotonic, or `Ratio` roll
/// encounters non-positive prices.
pub fn stitch_continuous_futures(
    bars: &[DatedFuturesBar],
    method: RollMethod,
) -> Result<StitchedFuturesSeries> {
    if bars.is_empty() {
        return Err(Error::invalid("futures.bars", "bars cannot be empty"));
    }
    for idx in 1..bars.len() {
        if bars[idx].timestamp_ns <= bars[idx - 1].timestamp_ns {
            return Err(Error::invalid(
                "futures.timestamps",
                "DatedFuturesBar series must be strictly increasing in timestamp_ns",
            ));
        }
    }
    if method == RollMethod::Ratio
        && bars
            .iter()
            .any(|b| b.raw_close <= 0.0 || b.roll_to_next.is_some_and(|(_, nxt_px)| nxt_px <= 0.0))
    {
        return Err(Error::invalid(
            "futures.ratio_prices",
            "Ratio roll stitching requires strictly positive contract prices",
        ));
    }

    let n = bars.len();
    let mut adjusted = vec![0.0_f64; n];
    let mut additive_shift = 0.0_f64;
    let mut mult_factor = 1.0_f64;
    let mut rolls_rev = Vec::new();

    for idx in (0..n).rev() {
        let b = bars[idx];
        // Note: if `b.roll_to_next` is set on bar `idx`, bar `idx` is the LAST bar of `b.contract_symbol`
        // before switching to `next_sym` on bar `idx + 1`, so the gap applies to `0..=idx`!
        if let Some((next_sym, next_close_same_ts)) = b.roll_to_next {
            let jump = next_close_same_ts - b.raw_close;
            rolls_rev.push(RollEvent {
                timestamp_ns: b.timestamp_ns,
                from_contract: b.contract_symbol,
                to_contract: next_sym,
                basis_jump: jump,
            });
            match method {
                RollMethod::BackwardPanama => additive_shift += jump,
                RollMethod::Ratio => mult_factor *= next_close_same_ts / b.raw_close,
                RollMethod::Unadjusted => {}
            }
        }
        adjusted[idx] = match method {
            RollMethod::BackwardPanama => b.raw_close + additive_shift,
            RollMethod::Ratio => b.raw_close * mult_factor,
            RollMethod::Unadjusted => b.raw_close,
        };
    }

    rolls_rev.reverse();
    Ok(StitchedFuturesSeries {
        timestamps_ns: bars.iter().map(|b| b.timestamp_ns).collect(),
        adjusted_closes: adjusted,
        raw_closes: bars.iter().map(|b| b.raw_close).collect(),
        active_contracts: bars.iter().map(|b| b.contract_symbol).collect(),
        roll_events: rolls_rev,
    })
}
