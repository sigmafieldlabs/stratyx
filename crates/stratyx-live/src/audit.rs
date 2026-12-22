//! Lock-free operator [`TradingState`] (`Enabled`, `ReduceOnly`, `Disabled`) and causal
//! [`AuditTick`] telemetry stream for live workstation monitoring and post-mortem replay (`U6`).

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

use serde::{Deserialize, Serialize};
use stratyx_core::{ClientOrderId, LotQty, Side, SymbolId, UnixNanos, VenueId};

/// Runtime operator execution state governing new order admissions inside [`crate::LiveEngineRunner`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum TradingState {
    /// Normal active execution subject to all pre-trade risk firewalls.
    Enabled,
    /// Risk-unwinding mode: permits ONLY orders that strictly decrease absolute net symbol inventory.
    ReduceOnly,
    /// Operator pause: blocks all new order submissions while continuing market-data & fill reconciliation.
    Disabled,
}

impl TradingState {
    const fn to_u8(self) -> u8 {
        match self {
            Self::Enabled => 0,
            Self::ReduceOnly => 1,
            Self::Disabled => 2,
        }
    }

    const fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Enabled,
            1 => Self::ReduceOnly,
            _ => Self::Disabled,
        }
    }
}

/// Hardware-atomic operator handle transitioning [`TradingState`] across threads with zero locks.
#[derive(Debug, Clone)]
pub struct TradingStateSwitch {
    state: Arc<AtomicU8>,
}

impl Default for TradingStateSwitch {
    fn default() -> Self {
        Self::new(TradingState::Enabled)
    }
}

impl TradingStateSwitch {
    /// Initializes a [`TradingStateSwitch`] in `initial`.
    #[must_use]
    pub fn new(initial: TradingState) -> Self {
        Self {
            state: Arc::new(AtomicU8::new(initial.to_u8())),
        }
    }

    /// Reads current [`TradingState`] (`Acquire` ordering).
    #[must_use]
    pub fn current(&self) -> TradingState {
        TradingState::from_u8(self.state.load(Ordering::Acquire))
    }

    /// Atomically updates [`TradingState`] (`AcqRel` ordering), returning the prior state.
    pub fn set(&self, next: TradingState) -> TradingState {
        TradingState::from_u8(self.state.swap(next.to_u8(), Ordering::AcqRel))
    }
}

/// Causal state-transition payload recorded inside an [`AuditTick`] (`U6`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum AuditEventKind {
    /// Operator or risk supervisor transitioned [`TradingState`].
    TradingStateChanged {
        /// Prior state.
        from: TradingState,
        /// New active state.
        to: TradingState,
    },
    /// Market-data book update drained from feed.
    MarketTickObserved {
        /// Updated instrument symbol.
        symbol: SymbolId,
    },
    /// Synchronous pre-trade risk gate evaluation outcome.
    RiskEvaluated {
        /// Evaluated order ID.
        client_order_id: ClientOrderId,
        /// Target symbol.
        symbol: SymbolId,
        /// Bitmask of any triggered risk breaches (`0 == PASS`).
        reject_mask: u32,
        /// `true` if approved for wire dispatch.
        approved: bool,
    },
    /// Approved order transmitted over execution gateway.
    OrderDispatched {
        /// Client order ID.
        client_order_id: ClientOrderId,
        /// Destination venue.
        venue_id: VenueId,
        /// Symbol.
        symbol: SymbolId,
        /// Buy or Sell side.
        side: Side,
        /// Order quantity in lots.
        qty: LotQty,
    },
    /// Execution fill or state update reconciled into OMS & cash ledger.
    ExecutionReconciled {
        /// Client order ID.
        client_order_id: ClientOrderId,
        /// Cumulative realized account PnL after reconciliation.
        realized_pnl_total: f64,
        /// Updated cash balance.
        cash_balance: f64,
    },
    /// Emergency `KillSwitch` + `Cancel-On-Disconnect` triggered.
    EmergencyKillSwitch {
        /// Count of working orders mass-canceled.
        canceled_orders: usize,
    },
}

/// Monotonically sequenced causal telemetry record emitted by [`crate::LiveEngineRunner`] (`U6`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct AuditTick {
    /// Strictly increasing 1-based causal sequence number.
    pub sequence: u64,
    /// Event timestamp in nanoseconds.
    pub timestamp_ns: UnixNanos,
    /// Causal transition payload.
    pub event: AuditEventKind,
}
