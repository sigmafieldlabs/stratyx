//! Branch-minimal SEC Rule 15c3-5 / MiFID II RTS 6 pre-trade risk firewall, MiFID II RTS 9
//! Order-to-Trade Ratio (`OTR`) throttle, and Knight-Capital duplicate runaway-loop guard (`OM03`).

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};
use stratyx_core::{Bps, LotQty, PriceTicks, Side, SymbolId, UnixNanos};

use crate::position::PositionTracker;

/// Atomic cross-thread emergency kill switch (`Acquire`/`Release` tripwire).
#[derive(Debug, Default)]
pub struct KillSwitch {
    tripped: AtomicBool,
}

impl KillSwitch {
    /// Creates an armed (untripped) [`KillSwitch`].
    #[must_use]
    pub const fn new() -> Self {
        Self {
            tripped: AtomicBool::new(false),
        }
    }

    /// Immediately trips the kill switch across all threads.
    pub fn trip(&self) {
        self.tripped.store(true, Ordering::Release);
    }

    /// Resets the kill switch after explicit operator verification.
    pub fn reset(&self) {
        self.tripped.store(false, Ordering::Release);
    }

    /// Returns `true` if the emergency kill switch is currently tripped.
    #[must_use]
    pub fn is_tripped(&self) -> bool {
        self.tripped.load(Ordering::Acquire)
    }
}

/// Bitmask accumulating every pre-trade risk rule violated by an outbound order (`0 == PASS`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct RiskRejectMask(pub u32);

impl RiskRejectMask {
    /// Order passed all pre-trade risk checks.
    pub const PASS: Self = Self(0);
    /// Emergency kill switch is active.
    pub const KILL_SWITCH_TRIPPED: u32 = 1 << 0;
    /// Order quantity is non-positive or exceeds `max_order_qty`.
    pub const MAX_ORDER_QTY: u32 = 1 << 1;
    /// Worst-case pending + filled exposure exceeds `max_position_qty`.
    pub const MAX_WORST_CASE_POSITION: u32 = 1 << 2;
    /// Limit price deviates from reference mid beyond `price_collar_bps`.
    pub const FAT_FINGER_PRICE_COLLAR: u32 = 1 << 3;
    /// Strategy intraday drawdown breached `max_drawdown_cash`.
    pub const DRAWDOWN_BREACH: u32 = 1 << 4;
    /// MiFID II Order-to-Trade Ratio (`OTR`) ceiling exceeded.
    pub const OTR_LIMIT_EXCEEDED: u32 = 1 << 5;
    /// Runaway duplicate-order loop detected within sliding micro/millisecond window.
    pub const DUPLICATE_RUNAWAY_LOOP: u32 = 1 << 6;

    /// Returns `true` when zero rejection bits are set.
    #[must_use]
    pub const fn is_pass(self) -> bool {
        self.0 == 0
    }
}

/// Configurable SEC Rule 15c3-5 pre-trade risk thresholds.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PreTradeRiskLimits {
    /// Maximum single-order quantity in lots.
    pub max_order_qty: LotQty,
    /// Maximum worst-case pending + filled absolute position in lots.
    pub max_position_qty: LotQty,
    /// Maximum adverse limit-price deviation from reference price in tenths-of-bps.
    pub price_collar_bps: Bps,
    /// Maximum permitted intraday loss in account quote currency (`> 0.0`).
    pub max_drawdown_cash: f64,
}

/// Stack-resident candidate limit-order packet passed into [`PreTradeRiskGate::check_limit_order`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct LimitOrderRiskInput {
    /// Order direction.
    pub side: Side,
    /// Candidate quantity in lots.
    pub qty: LotQty,
    /// Candidate limit price in ticks.
    pub limit_price: PriceTicks,
    /// Current NBBO mid or reference price in ticks.
    pub reference_price: PriceTicks,
    /// Realized + unrealized intraday drawdown in quote currency (`>= 0.0`).
    pub intraday_drawdown_cash: f64,
}

/// Non-bypassable allocation-free pre-trade firewall evaluated on every outbound order.
#[derive(Debug, Clone, Copy)]
pub struct PreTradeRiskGate {
    limits: PreTradeRiskLimits,
}

impl PreTradeRiskGate {
    /// Constructs a [`PreTradeRiskGate`] enforcing `limits`.
    #[must_use]
    pub const fn new(limits: PreTradeRiskLimits) -> Self {
        Self { limits }
    }

    /// Configured limits.
    #[must_use]
    pub const fn limits(&self) -> PreTradeRiskLimits {
        self.limits
    }

    /// Evaluates all pre-trade risk rules simultaneously, accumulating every triggered bit flag.
    #[must_use]
    pub fn check_limit_order(
        &self,
        kill_switch: &KillSwitch,
        position: &PositionTracker,
        input: &LimitOrderRiskInput,
    ) -> RiskRejectMask {
        let mut mask = 0_u32;

        if kill_switch.is_tripped() {
            mask |= RiskRejectMask::KILL_SWITCH_TRIPPED;
        }
        if input.qty.0 <= 0 || input.qty > self.limits.max_order_qty {
            mask |= RiskRejectMask::MAX_ORDER_QTY;
        }
        if position.projected_abs_exposure(input.side, input.qty) > self.limits.max_position_qty.0 {
            mask |= RiskRejectMask::MAX_WORST_CASE_POSITION;
        }
        if input.reference_price.0 > 0 {
            let max_dev =
                (input.reference_price.0 as f64) * self.limits.price_collar_bps.as_fraction();
            let breached = match input.side {
                Side::Buy => (input.limit_price.0 - input.reference_price.0) as f64 > max_dev,
                Side::Sell => (input.reference_price.0 - input.limit_price.0) as f64 > max_dev,
            };
            if breached {
                mask |= RiskRejectMask::FAT_FINGER_PRICE_COLLAR;
            }
        }
        if input.intraday_drawdown_cash > self.limits.max_drawdown_cash {
            mask |= RiskRejectMask::DRAWDOWN_BREACH;
        }

        RiskRejectMask(mask)
    }
}

/// MiFID II RTS 9 Order-to-Trade Ratio (`OTR`) regulator enforcing
/// `(order_messages / (trade_fills + 1)) <= max_otr` once `grace_orders` have been sent.
#[derive(Debug, Clone, Copy)]
pub struct OtrThrottle {
    max_otr: f64,
    grace_orders: u64,
    order_messages: u64,
    trade_fills: u64,
}

impl OtrThrottle {
    /// Creates an [`OtrThrottle`] with `max_otr > 1.0` and initial `grace_orders` allowance.
    #[must_use]
    pub const fn new(max_otr: f64, grace_orders: u64) -> Self {
        Self {
            max_otr,
            grace_orders,
            order_messages: 0,
            trade_fills: 0,
        }
    }

    /// Current observed Laplace-smoothed Order-to-Trade Ratio `orders / (fills + 1)`.
    #[must_use]
    pub fn current_ratio(&self) -> f64 {
        (self.order_messages as f64) / (self.trade_fills.saturating_add(1) as f64)
    }

    /// Records a trade execution fill (improving OTR budget).
    pub fn on_fill(&mut self) {
        self.trade_fills = self.trade_fills.saturating_add(1);
    }

    /// Checks whether one additional order/modify/cancel message is allowed and increments counter.
    pub fn try_record_order_message(&mut self) -> bool {
        let next_msgs = self.order_messages.saturating_add(1);
        if next_msgs > self.grace_orders {
            let projected_ratio = (next_msgs as f64) / (self.trade_fills.saturating_add(1) as f64);
            if projected_ratio > self.max_otr {
                return false;
            }
        }
        self.order_messages = next_msgs;
        true
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct OrderFingerprint {
    ts_ns: UnixNanos,
    symbol: SymbolId,
    side: Side,
    price: PriceTicks,
    qty: LotQty,
}

/// Sliding-window runaway-loop circuit breaker (Knight Capital 2012 defense) tripping when more
/// than `max_identical_in_window` identical `(symbol, side, price, qty)` orders fire within `window_ns`.
#[derive(Debug, Clone)]
pub struct DuplicateLoopGuard {
    window_ns: u64,
    max_identical_in_window: usize,
    recent: VecDeque<OrderFingerprint>,
}

impl DuplicateLoopGuard {
    /// Creates a [`DuplicateLoopGuard`].
    #[must_use]
    pub fn new(window_ns: u64, max_identical_in_window: usize) -> Self {
        Self {
            window_ns,
            max_identical_in_window: max_identical_in_window.max(1),
            recent: VecDeque::with_capacity(64),
        }
    }

    /// Evaluates candidate order fingerprint at `ts_ns`; returns `false` if a runaway duplicate
    /// loop is detected!
    pub fn check_and_record(
        &mut self,
        ts_ns: UnixNanos,
        symbol: SymbolId,
        side: Side,
        price: PriceTicks,
        qty: LotQty,
    ) -> bool {
        while let Some(front) = self.recent.front() {
            if ts_ns.saturating_duration_since(front.ts_ns) > self.window_ns {
                let _ = self.recent.pop_front();
            } else {
                break;
            }
        }
        let matches = self
            .recent
            .iter()
            .filter(|f| f.symbol == symbol && f.side == side && f.price == price && f.qty == qty)
            .count();
        if matches >= self.max_identical_in_window {
            return false;
        }
        self.recent.push_back(OrderFingerprint {
            ts_ns,
            symbol,
            side,
            price,
            qty,
        });
        true
    }
}
