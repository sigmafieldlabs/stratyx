//! Ergonomic [`RiskPolicy`] fluent builder wrapping SEC Rule 15c3-5 / MiFID II RTS 6 & RTS 9
//! pre-trade risk limits, OTR throttles, and runaway-loop circuit breakers.

use serde::{Deserialize, Serialize};
use stratyx_core::{Bps, LotQty, Result, ValidationReport};
use stratyx_oms::PreTradeRiskLimits;

/// Unified pre-trade risk & regulatory compliance specification for backtest, paper, and live runs.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(default)]
pub struct RiskPolicy {
    /// Maximum single child-order size in lots.
    pub max_order_lots: i64,
    /// Maximum worst-case `|net_position + pending_open|` exposure in lots.
    pub max_position_lots: i64,
    /// Maximum fat-finger limit-price deviation from reference mid in whole basis points.
    pub price_collar_whole_bps: i32,
    /// Maximum intraday drawdown loss in quote currency before kill-switch trip.
    pub max_drawdown_cash: f64,
    /// MiFID II RTS 9 maximum smoothed Order-to-Trade Ratio (`orders / (fills + 1)`).
    pub max_otr: f64,
    /// Initial OTR grace message allowance prior to ratio enforcement.
    pub otr_grace_orders: u64,
    /// Duplicate runaway-loop sliding window in nanoseconds.
    pub duplicate_window_ns: u64,
    /// Maximum identical orders permitted within `duplicate_window_ns`.
    pub max_identical_orders: usize,
}

impl Default for RiskPolicy {
    fn default() -> Self {
        Self::institutional_default()
    }
}

impl RiskPolicy {
    /// Institutional multi-asset desk defaults (`max_order = 5,000`, `max_pos = 25,000`,
    /// `collar = 150 bps`, `max_dd = $100,000`, `OTR <= 20`).
    #[must_use]
    pub const fn institutional_default() -> Self {
        Self {
            max_order_lots: 5_000,
            max_position_lots: 25_000,
            price_collar_whole_bps: 150,
            max_drawdown_cash: 100_000.0,
            max_otr: 20.0,
            otr_grace_orders: 25,
            duplicate_window_ns: 10_000_000, // 10ms
            max_identical_orders: 4,
        }
    }

    /// Starts a fluent [`RiskPolicyBuilder`].
    #[must_use]
    pub const fn builder() -> RiskPolicyBuilder {
        RiskPolicyBuilder {
            inner: Self::institutional_default(),
        }
    }

    /// Validates all parameters simultaneously into a multi-issue [`ValidationReport`].
    ///
    /// # Errors
    ///
    /// Returns [`stratyx_core::Error::Validation`] listing every violated constraint.
    pub fn validate(&self) -> Result<()> {
        let mut rep = ValidationReport::new();
        if self.max_order_lots <= 0 {
            rep.push("risk_policy.max_order_lots", "must be > 0");
        }
        if self.max_position_lots < self.max_order_lots {
            rep.push("risk_policy.max_position_lots", "must be >= max_order_lots");
        }
        if self.price_collar_whole_bps <= 0 {
            rep.push("risk_policy.price_collar_whole_bps", "must be > 0");
        }
        if !(self.max_drawdown_cash > 0.0 && self.max_drawdown_cash.is_finite()) {
            rep.push("risk_policy.max_drawdown_cash", "must be finite and > 0");
        }
        if !(self.max_otr >= 1.0 && self.max_otr.is_finite()) {
            rep.push("risk_policy.max_otr", "must be finite and >= 1.0");
        }
        if self.max_identical_orders == 0 {
            rep.push("risk_policy.max_identical_orders", "must be >= 1");
        }
        rep.into_result()
    }

    /// Lowers into Tier-2 [`PreTradeRiskLimits`].
    #[must_use]
    pub const fn to_pre_trade_limits(&self) -> PreTradeRiskLimits {
        PreTradeRiskLimits {
            max_order_qty: LotQty(self.max_order_lots),
            max_position_qty: LotQty(self.max_position_lots),
            price_collar_bps: Bps::from_whole_bps(self.price_collar_whole_bps),
            max_drawdown_cash: self.max_drawdown_cash,
        }
    }
}

/// Fluent builder for [`RiskPolicy`] ending in `.build()?`.
#[derive(Debug, Clone, Copy)]
pub struct RiskPolicyBuilder {
    inner: RiskPolicy,
}

impl RiskPolicyBuilder {
    /// Sets maximum single-order size in lots.
    #[must_use]
    pub const fn max_order_lots(mut self, lots: i64) -> Self {
        self.inner.max_order_lots = lots;
        self
    }

    /// Sets maximum worst-case net + pending open exposure in lots.
    #[must_use]
    pub const fn max_position_lots(mut self, lots: i64) -> Self {
        self.inner.max_position_lots = lots;
        self
    }

    /// Sets fat-finger price collar in whole basis points (`100` = `1.00%`).
    #[must_use]
    pub const fn price_collar_whole_bps(mut self, bps: i32) -> Self {
        self.inner.price_collar_whole_bps = bps;
        self
    }

    /// Sets maximum intraday cash drawdown limit.
    #[must_use]
    pub const fn max_drawdown_cash(mut self, cash: f64) -> Self {
        self.inner.max_drawdown_cash = cash;
        self
    }

    /// Sets MiFID II RTS 9 maximum Order-to-Trade Ratio (`OTR`).
    #[must_use]
    pub const fn max_otr(mut self, max_otr: f64) -> Self {
        self.inner.max_otr = max_otr;
        self
    }

    /// Configures Knight-Capital duplicate runaway-loop guard `(window_ns, max_identical)`.
    #[must_use]
    pub const fn duplicate_loop_guard(mut self, window_ns: u64, max_identical: usize) -> Self {
        self.inner.duplicate_window_ns = window_ns;
        self.inner.max_identical_orders = max_identical;
        self
    }

    /// Validates all risk thresholds and returns [`RiskPolicy`].
    ///
    /// # Errors
    ///
    /// Returns [`stratyx_core::Error::Validation`] if any threshold is invalid.
    pub fn build(self) -> Result<RiskPolicy> {
        self.inner.validate()?;
        Ok(self.inner)
    }
}
