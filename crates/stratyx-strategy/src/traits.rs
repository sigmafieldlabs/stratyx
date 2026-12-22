//! Write-once, run-everywhere `Strategy` and `StrategyContext` abstractions.

use serde::{Deserialize, Serialize};
use stratyx_book::{OrderFlags, TimeInForce, TopOfBook};
use stratyx_core::{ClientOrderId, LotQty, PriceTicks, Side, SymbolId, UnixNanos, VenueId};
use stratyx_data::{Bar, FundamentalPoint, OptionChainSnapshot};
use stratyx_oms::OrderType;

/// Outbound order or cancellation intent emitted by a [`Strategy`] callback.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum OrderCommand {
    /// Submit a new child order.
    Submit {
        /// Destination venue.
        venue: VenueId,
        /// Traded symbol.
        symbol: SymbolId,
        /// Direction.
        side: Side,
        /// Pricing instruction.
        order_type: OrderType,
        /// Quantity in lots.
        qty: LotQty,
        /// Time in force.
        tif: TimeInForce,
        /// Post-only / iceberg execution flags.
        flags: OrderFlags,
    },
    /// Submit a contingent Stop, Stop-Limit, or Trailing-Stop order.
    SubmitContingent {
        /// Destination venue.
        venue: VenueId,
        /// Traded symbol.
        symbol: SymbolId,
        /// Direction.
        side: Side,
        /// Stop trigger price in integer ticks.
        trigger_price: PriceTicks,
        /// Optional limit price once triggered (`None` triggers a market fill).
        limit_price: Option<PriceTicks>,
        /// Optional trailing offset in ticks (`> 0` enables dynamic high/low watermark trailing).
        trailing_offset_ticks: Option<i64>,
        /// Quantity in lots.
        qty: LotQty,
        /// Time in force.
        tif: TimeInForce,
    },
    /// Submit an atomic entry + OCO Take-Profit & Stop-Loss bracket order (`OTOCO`).
    SubmitBracket {
        /// Destination venue.
        venue: VenueId,
        /// Traded symbol.
        symbol: SymbolId,
        /// Entry direction.
        entry_side: Side,
        /// Optional entry limit price (`None` submits a market entry).
        entry_limit_price: Option<PriceTicks>,
        /// Profit-taking limit exit price in ticks.
        take_profit_price: PriceTicks,
        /// Protective stop-loss trigger price in ticks.
        stop_loss_price: PriceTicks,
        /// Quantity in lots.
        qty: LotQty,
    },
    /// Modify/amend an existing working client order in place (`CancelReplace`).
    Amend {
        /// Target working client order identifier.
        client_order_id: ClientOrderId,
        /// Optional updated limit price (`None` keeps existing price).
        new_limit_price: Option<PriceTicks>,
        /// Optional updated total quantity (`None` keeps existing quantity).
        new_qty: Option<LotQty>,
    },
    /// Cancel an existing working client order.
    Cancel {
        /// Target client order identifier.
        client_order_id: ClientOrderId,
    },
    /// Emergency mass cancel across a symbol or entire strategy.
    CancelAll {
        /// Optional symbol filter (`None` cancels across all symbols owned by strategy).
        symbol: Option<SymbolId>,
    },
}

/// Execution environment context passed into [`Strategy`] callbacks identically in replay and live.
pub trait StrategyContext {
    /// Current deterministic simulation or live engine timestamp.
    fn now_ns(&self) -> UnixNanos;

    /// Queues an outbound [`OrderCommand`] through the pre-trade risk gate.
    fn submit_command(&mut self, command: OrderCommand);

    /// Current signed position in lots for `symbol` (`0` if flat or untracked by minimal harness).
    fn position_lots(&self, _symbol: SymbolId) -> LotQty {
        LotQty::ZERO
    }

    /// Current available cash balance in reporting currency (`0.0` if untracked by minimal harness).
    fn cash_balance(&self) -> f64 {
        0.0
    }
}

/// Unified multi-frequency strategy interface supporting L1/L2/L3 microstructure, bars, PIT
/// fundamentals, option chains, fills, and scheduled timers.
pub trait Strategy {
    /// Invoked once when a backtest, replay, or live/paper session initializes.
    fn on_start<C: StrategyContext>(&mut self, _ctx: &mut C) {}

    /// Invoked once when a backtest, replay, or live/paper session shuts down cleanly.
    fn on_stop<C: StrategyContext>(&mut self, _ctx: &mut C) {}

    /// Invoked on top-of-book (`BBO`) updates.
    fn on_book_top<C: StrategyContext>(
        &mut self,
        _ctx: &mut C,
        _symbol: SymbolId,
        _bbo: TopOfBook,
    ) {
    }

    /// Invoked on public aggressor trade prints (`ExecuteOrder` / tape ticks).
    fn on_trade<C: StrategyContext>(
        &mut self,
        _ctx: &mut C,
        _symbol: SymbolId,
        _price: PriceTicks,
        _qty: LotQty,
        _aggressor: Side,
    ) {
    }

    /// Invoked when a time, volume, dollar, or imbalance [`Bar`] seals.
    fn on_bar<C: StrategyContext>(&mut self, _ctx: &mut C, _bar: &Bar) {}

    /// Invoked when a point-in-time [`FundamentalPoint`] becomes publicly visible.
    fn on_fundamental<C: StrategyContext>(&mut self, _ctx: &mut C, _point: &FundamentalPoint) {}

    /// Invoked on synchronous [`OptionChainSnapshot`] updates.
    fn on_option_chain<C: StrategyContext>(&mut self, _ctx: &mut C, _chain: &OptionChainSnapshot) {}

    /// Invoked on execution fill confirmation.
    fn on_fill<C: StrategyContext>(
        &mut self,
        _ctx: &mut C,
        _client_order_id: ClientOrderId,
        _fill_price: PriceTicks,
        _fill_qty: LotQty,
    ) {
    }

    /// Invoked when an exchange matching engine acknowledges order acceptance (`Open`).
    fn on_order_ack<C: StrategyContext>(&mut self, _ctx: &mut C, _client_order_id: ClientOrderId) {}

    /// Invoked when an in-flight cancel request loses a wire race against an execution fill
    /// (`CancelReject` race).
    fn on_cancel_reject<C: StrategyContext>(
        &mut self,
        _ctx: &mut C,
        _client_order_id: ClientOrderId,
    ) {
    }

    /// Invoked on multi-venue top-of-book updates tagged with `venue`.
    fn on_venue_book_top<C: StrategyContext>(
        &mut self,
        ctx: &mut C,
        _venue: VenueId,
        symbol: SymbolId,
        bbo: TopOfBook,
    ) {
        self.on_book_top(ctx, symbol, bbo);
    }

    /// Invoked on scheduled nanosecond timer wakeups.
    fn on_timer<C: StrategyContext>(&mut self, _ctx: &mut C, _ts: UnixNanos) {}
}
