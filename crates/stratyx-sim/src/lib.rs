//! Dual-speed historical backtesting and live paper-venue simulation (`P2`: `SM01`–`SM02`):
//! 1. Multi-asset columnar vectorised backtester & parameter-grid sweep engine
//!    ([`MultiAssetVectorBacktest`], [`run_multi_asset_backtest`], [`evaluate_vector_sweep`]);
//! 2. Nanosecond min-heap discrete-event simulator ([`EventSimulator`]) and queue-position-aware
//!    exchange matching harness ([`L3ReplaySimulator`]) modeling asymmetric wire/ack latencies and
//!    realistic in-flight `CancelReject` race conditions.
//!
//! Pure Rust and `wasm32-unknown-unknown` compatible.

pub mod event_loop;
pub mod latency;
pub mod mft_simulator;
pub mod multi_venue;
pub mod queue;
pub mod replay;
pub mod walk_forward;

pub use event_loop::{
    EventSimulator, MultiAssetBacktestResult, MultiAssetVectorBacktest, SimEvent, SimEventPayload,
    VectorBacktestConfig, evaluate_vector_sweep, run_multi_asset_backtest,
};
pub use latency::{DeterministicRng, LatencyProfile};
pub use mft_simulator::{
    MftSimulatedFill, MftSimulationConfig, MftSimulationResult, MultiAssetEventSimulator,
};
pub use multi_venue::{
    MultiVenueFeedEvent, MultiVenueReplayResult, MultiVenueSimulator, VenueEndpointConfig,
    VenueSymbolKey,
};
pub use queue::{QueueDepletionModel, RestingQueuePosition};
pub use replay::{
    L3BookReplayBundle, L3DepthHeatmapSnapshot, L3ReplayConfig, L3ReplayResult, L3ReplaySimulator,
    QueueDepletionTracePoint, QueueOrderTraceState, SimulatedOrderAck,
};
pub use walk_forward::{
    ValidationSplitMode, WalkForwardFoldSummary, WalkForwardValidationResult,
    run_walk_forward_validation,
};
