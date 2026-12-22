//! Institutional agency execution schedulers (`Almgren–Chriss` with real-time alpha tilt,
//! `Obizhaeva–Wang` transient resilience, `TWAP`, U-shape seasonality `VWAP`, `Bounded POV`,
//! multi-leg spread legging controllers), Cartea–Jaimungal tactical child pegging, and
//! Dark/Inverted/Lit Multi-Venue Smart Order Routing (`P5`: `EX01`–`EX02`).
//!
//! Pure Rust and `wasm32-unknown-unknown` compatible.

pub mod basket;
pub mod parent;
pub mod sor;
pub mod trajectory;

pub use basket::{MultiAssetAcSchedule, MultiAssetAcSpec, multi_asset_almgren_chriss_schedule};
pub use parent::{ExecutionBenchmark, ParentOrder};
pub use sor::{
    CarteaJaimungalPegger, ChildPlacementTactic, HybridSorConfig, RoutedSlice, SmartOrderRouter,
    TacticalPegInput, VenueQuoteSnapshot,
};
pub use trajectory::{
    BoundedPovConfig, BoundedPovController, MultiLegSpreadExecutor, ObizhaevaWangSchedule,
    SpreadLegQuote, almgren_chriss_alpha_tilted_schedule, almgren_chriss_inventory_schedule,
    equity_u_shape_volume_profile, obizhaeva_wang_inventory_schedule, obizhaeva_wang_schedule,
    twap_inventory_schedule, vwap_inventory_schedule,
};
