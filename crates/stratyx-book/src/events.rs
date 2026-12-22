//! Canonical normalized limit-order-book events and order execution flags.

use serde::{Deserialize, Serialize};
use stratyx_core::{EventTimestamps, LotQty, PriceTicks, Side, SymbolId, VenueOrderId};

/// Time-in-force horizon governing resting vs. immediate order expiration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum TimeInForce {
    /// Good-Til-Canceled resting order.
    Gtc,
    /// Immediate-Or-Cancel (partial fill allowed, remainder canceled immediately).
    Ioc,
    /// Fill-Or-Kill (entire quantity must fill immediately or order cancels cleanly).
    Fok,
    /// Good-for-Day regular session order.
    Day,
    /// Good-Til-Date expiring at the given UNIX nanosecond deadline.
    Gtd {
        /// Expiration timestamp in nanoseconds.
        expire_ns: u64,
    },
}

/// Self-Trade Prevention (`STP`) policy enforced when orders from the same group cross.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum SelfTradePrevention {
    /// No self-trade check performed at this layer.
    None,
    /// Cancel incoming aggressive order.
    CancelNewest,
    /// Cancel resting passive order.
    CancelOldest,
    /// Cancel both resting and incoming orders.
    CancelBoth,
    /// Decrement smaller quantity from larger and cancel smaller order without printing a trade.
    DecrementAndCancel,
}

/// Execution modifier flags (`PostOnly / ALO`, `PostOnlySlide`, hidden/iceberg display size).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct OrderFlags {
    /// Rejects or reprices order if it would cross the opposite BBO on entry (`Add-Liquidity-Only`).
    pub post_only: bool,
    /// When `post_only` is `true`, automatically slides a crossing limit price 1 tick inside the
    /// opposite touch (`Price-to-Comply`) instead of rejecting with `PostOnlyWouldCross`.
    #[serde(default)]
    pub post_only_slide: bool,
    /// Optional visible iceberg peak quantity (`None` indicates 100% lit order).
    pub display_qty: Option<LotQty>,
}

/// Normalized L2/L3 order-book mutation emitted by wire decoders or replay logs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum BookEvent {
    /// New order added to the L3 queue.
    AddOrder {
        /// Instrument identifier.
        symbol: SymbolId,
        /// Venue order identifier.
        order_id: VenueOrderId,
        /// Order side.
        side: Side,
        /// Limit price in ticks.
        price: PriceTicks,
        /// Added quantity in lots.
        qty: LotQty,
        /// Event timestamps.
        timestamps: EventTimestamps,
    },
    /// Partial or full cancellation of an existing L3 order.
    CancelOrder {
        /// Instrument identifier.
        symbol: SymbolId,
        /// Venue order identifier.
        order_id: VenueOrderId,
        /// Canceled quantity in lots.
        canceled_qty: LotQty,
        /// Event timestamps.
        timestamps: EventTimestamps,
    },
    /// Trade execution depleting resting liquidity.
    ExecuteOrder {
        /// Instrument identifier.
        symbol: SymbolId,
        /// Resting maker order identifier (`VenueOrderId(0)` on pure L2 feeds).
        maker_order_id: VenueOrderId,
        /// Aggressor side that initiated the cross.
        aggressor_side: Side,
        /// Execution price in ticks.
        price: PriceTicks,
        /// Executed quantity in lots.
        qty: LotQty,
        /// Event timestamps.
        timestamps: EventTimestamps,
    },
    /// Aggregated L2 price-level update (`total_qty == 0` removes the price level).
    UpdateLevel {
        /// Instrument identifier.
        symbol: SymbolId,
        /// Book side.
        side: Side,
        /// Price level in ticks.
        price: PriceTicks,
        /// Updated aggregate visible quantity.
        total_qty: LotQty,
        /// Updated resting order count (`0` if feed omits order count).
        order_count: u32,
        /// Event timestamps.
        timestamps: EventTimestamps,
    },
    /// Clears all resting levels (for example prior to applying a fresh book snapshot).
    Clear {
        /// Instrument identifier.
        symbol: SymbolId,
    },
}
