//! Deterministic Order Management System (`OMS`), OCO/Bracket order-group manager, FIFO/LIFO/AvgCost
//! multi-asset & perpetual-funding/Greeks ledger, SEC Rule 15c3-5 / MiFID II RTS 6 pre-trade risk
//! firewall (including OTR and runaway-loop circuit breakers), and market-abuse surveillance (`P3`:
//! `OM01`–`OM03`).
//!
//! Pure Rust and `wasm32-unknown-unknown` compatible.

pub mod manager;
pub mod margin;
pub mod order;
pub mod position;
pub mod risk_gate;
pub mod surveillance;

pub use manager::{OmsGroupLink, OmsManager};
pub use margin::{
    CashBook, OptionExpirationInput, OptionExpirationSettlement, PerpMarginTier, RegTMarginReport,
    SpanOptionLeg, evaluate_reg_t_margin, evaluate_span_scenario_margin,
    evaluate_tiered_perp_margin, settle_option_expiration,
};
pub use order::{Order, OrderState, OrderType};
pub use position::{
    AccountLedger, LotAccountingMethod, OpenLot, PortfolioGreeks, PositionTracker,
    isolated_perp_liquidation_price,
};
pub use risk_gate::{
    DuplicateLoopGuard, KillSwitch, LimitOrderRiskInput, OtrThrottle, PreTradeRiskGate,
    PreTradeRiskLimits, RiskRejectMask,
};
pub use surveillance::{MarketAbuseSurveillance, SurveillanceAlert};
