//! Unified `MarketDataFeed` and `ExecutionGateway` ports shared by paper venues and live adapters.

use serde::{Deserialize, Serialize};
use stratyx_book::BookEvent;
use stratyx_core::{
    ClientOrderId, LiquidityRole, LotQty, PriceTicks, Result, Side, SymbolId, UnixNanos, VenueId,
    VenueOrderId,
};
use stratyx_oms::Order;

/// Live venue transport and heartbeat health classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum ConnectionHealth {
    /// Disconnected prior to session logon or after clean shutdown.
    Disconnected,
    /// Transport handshaking or replaying sequence recovery snapshot.
    Synchronizing,
    /// Authenticated, synchronized, and within heartbeat SLA.
    Healthy,
    /// Missed heartbeat or sequence gap detected; new orders blocked until resynced.
    Degraded,
}

/// Static capability descriptor advertised by each [`ExecutionGateway`] implementation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct VenueCapabilities {
    /// Venue numeric identifier.
    pub venue_id: VenueId,
    /// Supports atomic `CancelReplace` / order modification in place.
    pub supports_amend: bool,
    /// Supports atomic multi-leg option combinations (`COB`).
    pub supports_multi_leg_options: bool,
    /// Supports exchange-side `Cancel-On-Disconnect` (`COD`) safety registration.
    pub supports_cancel_on_disconnect: bool,
    /// Supports `PostOnly` (`Add-Liquidity-Only`) rejection at matching engine.
    pub supports_post_only: bool,
}

/// Normalized inbound execution report emitted by an [`ExecutionGateway`] or [`crate::PaperVenueGateway`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum LiveExecutionReport {
    /// Venue acknowledged order acceptance.
    Accepted {
        /// Strategy client order identifier.
        client_order_id: ClientOrderId,
        /// Assigned exchange order identifier.
        venue_order_id: VenueOrderId,
        /// Venue event timestamp.
        timestamp_ns: UnixNanos,
    },
    /// Partial or complete fill execution.
    Filled {
        /// Strategy client order identifier.
        client_order_id: ClientOrderId,
        /// Assigned exchange order identifier.
        venue_order_id: VenueOrderId,
        /// Instrument symbol.
        symbol: SymbolId,
        /// Order side.
        side: Side,
        /// Fill price in integer ticks.
        fill_price: PriceTicks,
        /// Incremental filled quantity in lots.
        fill_qty: LotQty,
        /// Maker vs. Taker liquidity classification.
        role: LiquidityRole,
        /// Venue match timestamp.
        timestamp_ns: UnixNanos,
    },
    /// Order canceled at venue (by user cancel, IOC/PostOnly expiry, or COD).
    Canceled {
        /// Strategy client order identifier.
        client_order_id: ClientOrderId,
        /// Venue timestamp.
        timestamp_ns: UnixNanos,
    },
    /// Order rejected by venue matching engine or gateway.
    Rejected {
        /// Strategy client order identifier.
        client_order_id: ClientOrderId,
        /// Human-readable rejection reason.
        reason: String,
        /// Venue timestamp.
        timestamp_ns: UnixNanos,
    },
}

/// Port implemented by public BYOK market-data connectors and historical/paper replay drivers.
pub trait MarketDataFeed {
    /// Returns current session health.
    fn health(&self) -> ConnectionHealth;

    /// Subscribes to normalized order-book and trade events for `symbol`.
    ///
    /// # Errors
    ///
    /// Returns an error if subscription validation or wire framing fails.
    fn subscribe_book(&mut self, symbol: SymbolId) -> Result<()>;

    /// Polls the next normalized [`BookEvent`] when available without blocking.
    ///
    /// # Errors
    ///
    /// Returns an error if wire decoding fails.
    fn poll_next_event(&mut self) -> Result<Option<BookEvent>>;
}

/// Port implemented by public BYOK brokerage/exchange execution gateways and live `PaperVenue`.
pub trait ExecutionGateway {
    /// Advertised static venue capabilities.
    fn capabilities(&self) -> VenueCapabilities;

    /// Current order-entry session health.
    fn health(&self) -> ConnectionHealth;

    /// Dispatches a risk-approved [`Order`] to the venue and returns a tracking or venue ID.
    ///
    /// # Errors
    ///
    /// Returns an error if the session is unhealthy or serialization fails.
    fn submit_order(&mut self, order: &Order) -> Result<Option<VenueOrderId>>;

    /// Dispatches an order cancellation request for `client_order_id`.
    ///
    /// # Errors
    ///
    /// Returns an error if the order is unknown or the session is disconnected.
    fn cancel_order(&mut self, client_order_id: ClientOrderId) -> Result<()>;

    /// Polls the next normalized [`LiveExecutionReport`] from the order-entry or drop-copy stream.
    ///
    /// # Errors
    ///
    /// Returns an error if wire decoding fails.
    fn poll_execution_report(&mut self) -> Result<Option<LiveExecutionReport>> {
        Ok(None)
    }

    /// Triggers emergency `Cancel-On-Disconnect` (`COD`) or mass-cancel across working orders,
    /// returning the number of cancel commands dispatched.
    ///
    /// # Errors
    ///
    /// Returns an error if mass-cancel wire framing fails.
    fn cancel_all_on_disconnect(&mut self) -> Result<usize> {
        Ok(0)
    }
}
