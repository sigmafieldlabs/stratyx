//! Exhaustive order-lifecycle state machine handling partial fills and `CancelReject` races.

use serde::{Deserialize, Serialize};
use stratyx_book::{OrderFlags, SelfTradePrevention, TimeInForce};
use stratyx_core::{
    AccountId, ClientOrderId, Error, LotQty, PriceTicks, Result, Side, StrategyId, SymbolId,
    UnixNanos, VenueId, VenueOrderId,
};

/// Canonical order pricing instruction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum OrderType {
    /// Standard limit order capped at `limit_price`.
    Limit {
        /// Limit price in integer ticks.
        limit_price: PriceTicks,
    },
    /// Unpriced aggressive market sweep (subject to pre-trade price-collar limits).
    Market,
    /// Midpoint-pegged dark or lit order with an optional hard limit cap.
    MidpointPeg {
        /// Optional limit cap in ticks.
        limit_cap: Option<PriceTicks>,
    },
}

/// Deterministic order lifecycle state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum OrderState {
    /// Instantiated locally prior to pre-trade risk screening.
    New,
    /// Approved by [`crate::PreTradeRiskGate`] and awaiting wire dispatch.
    RiskApproved,
    /// Dispatched over gateway; awaiting venue acknowledgement.
    PendingSubmit,
    /// Acknowledged and resting or active at the venue with zero fills so far.
    Open,
    /// Active at the venue with `0 < filled_qty < original_qty`.
    PartiallyFilled,
    /// Cancel request in flight (fills can still arrive before venue processes cancel!).
    PendingCancel,
    /// Terminal: `filled_qty == original_qty`.
    Filled,
    /// Terminal: canceled cleanly by user, `IOC`/`FOK` expiry, or `STP`.
    Canceled,
    /// Terminal: rejected by pre-trade risk firewall or venue gateway.
    Rejected,
}

impl OrderState {
    /// Static label for structured error diagnostics.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::New => "New",
            Self::RiskApproved => "RiskApproved",
            Self::PendingSubmit => "PendingSubmit",
            Self::Open => "Open",
            Self::PartiallyFilled => "PartiallyFilled",
            Self::PendingCancel => "PendingCancel",
            Self::Filled => "Filled",
            Self::Canceled => "Canceled",
            Self::Rejected => "Rejected",
        }
    }

    /// Returns `true` when the order can no longer emit fills or state changes.
    #[must_use]
    pub const fn is_terminal(self) -> bool {
        matches!(self, Self::Filled | Self::Canceled | Self::Rejected)
    }
}

/// Tracked OMS order record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Order {
    /// Client-assigned unique order identifier.
    pub client_order_id: ClientOrderId,
    /// Optional venue-assigned order identifier once acknowledged.
    pub venue_order_id: Option<VenueOrderId>,
    /// Owning strategy identifier.
    pub strategy_id: StrategyId,
    /// Trading account identifier.
    pub account_id: AccountId,
    /// Target execution venue.
    pub venue_id: VenueId,
    /// Traded instrument.
    pub symbol: SymbolId,
    /// Buy or Sell direction.
    pub side: Side,
    /// Order pricing type.
    pub order_type: OrderType,
    /// Time-in-force policy.
    pub tif: TimeInForce,
    /// Execution flags (`post_only`, iceberg `display_qty`).
    pub flags: OrderFlags,
    /// Self-trade prevention mode.
    pub stp: SelfTradePrevention,
    /// Original submitted quantity in lots (`> 0`).
    pub original_qty: LotQty,
    /// Cumulative executed quantity in lots.
    pub filled_qty: LotQty,
    /// Current lifecycle state.
    pub state: OrderState,
    /// Creation timestamp.
    pub created_ns: UnixNanos,
}

impl Order {
    /// Remaining unfilled open quantity (`0` once terminal).
    #[must_use]
    pub fn leaves_qty(&self) -> LotQty {
        if self.state.is_terminal() {
            LotQty::ZERO
        } else {
            LotQty(self.original_qty.0.saturating_sub(self.filled_qty.0))
        }
    }

    /// Applies an execution fill of `fill_qty` lots, handling fills arriving during `PendingCancel`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidStateTransition`] or [`Error::Validation`] if the order is terminal
    /// or `filled_qty + fill_qty > original_qty`.
    pub fn apply_fill(&mut self, fill_qty: LotQty) -> Result<()> {
        if fill_qty.0 <= 0 {
            return Err(Error::invalid("order.fill_qty", "fill_qty must be > 0"));
        }
        if !matches!(
            self.state,
            OrderState::PendingSubmit
                | OrderState::Open
                | OrderState::PartiallyFilled
                | OrderState::PendingCancel
        ) {
            return Err(Error::InvalidStateTransition {
                machine: "OrderState",
                from: self.state.label(),
                to: OrderState::Filled.label(),
            });
        }
        let next_filled = self.filled_qty.checked_add(fill_qty)?;
        if next_filled > self.original_qty {
            return Err(Error::invalid(
                "order.fill_qty",
                "cumulative filled_qty cannot exceed original_qty",
            ));
        }
        self.filled_qty = next_filled;
        if self.filled_qty == self.original_qty {
            self.state = OrderState::Filled;
        } else if self.state != OrderState::PendingCancel {
            self.state = OrderState::PartiallyFilled;
        }
        Ok(())
    }

    /// Handles an exchange `CancelReject` race by restoring `PendingCancel` to `Open`/`PartiallyFilled`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidStateTransition`] if the order is not currently `PendingCancel` or
    /// already `Filled`.
    pub fn on_cancel_rejected(&mut self) -> Result<()> {
        if self.state == OrderState::Filled {
            return Ok(());
        }
        if self.state != OrderState::PendingCancel {
            return Err(Error::InvalidStateTransition {
                machine: "OrderState",
                from: self.state.label(),
                to: OrderState::Open.label(),
            });
        }
        self.state = if self.filled_qty.0 > 0 {
            OrderState::PartiallyFilled
        } else {
            OrderState::Open
        };
        Ok(())
    }
}
