//! Foundational domain primitives, fixed-point microstructure arithmetic, identifiers, clocks,
//! multi-asset product specifications, and structured errors for **Stratyx**.
//!
//! This crate performs zero OS, file, socket, or async-runtime I/O and compiles cleanly for
//! `wasm32-unknown-unknown`.

pub mod calendar;
pub mod economics;
pub mod error;
pub mod fixed;
pub mod ids;
pub mod instrument;
pub mod time;

pub use calendar::{
    CivilDate, ExchangeCalendar, LuldPriceBands, RegShoSsrState, SessionPhase, good_friday,
    is_nyse_early_close, is_nyse_holiday, nth_weekday_of_month, third_friday_of_month,
    us_eastern_utc_offset_secs,
};
pub use economics::{FeeSchedule, LiquidityRole, MarginModelSpec, Side};
pub use error::{Error, Result, ValidationIssue, ValidationReport};
pub use fixed::{Bps, LotQty, PriceTicks, TickLadder, TickRule, TickScale};
pub use ids::{AccountId, ClientOrderId, StrategyId, SymbolId, VenueId, VenueOrderId};
pub use instrument::{
    AmmCurveKind, AmmPoolSpec, AssetClass, CreditCdsSpec, CryptoPerpetualSpec, DatedFuturesSpec,
    FixedIncomeBondSpec, FxForwardSpec, InstrumentSpec, InterestRateSwapSpec, MultiLegOptionSpec,
    OptionContractSpec, OptionLeg, OptionRight, SettlementStyle,
};
pub use time::{Clock, EventTimestamps, ManualClock, SimClock, UnixNanos};
