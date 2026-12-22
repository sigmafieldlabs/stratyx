//! Deterministic nanosecond timestamps and monomorphized clock abstractions.

use serde::{Deserialize, Serialize};

/// Monotonic or UNIX-epoch timestamp in integer nanoseconds (`10^-9` seconds).
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct UnixNanos(pub u64);

impl UnixNanos {
    /// Zero nanosecond constant.
    pub const ZERO: Self = Self(0);
    /// Nanoseconds per microsecond (`1_000`).
    pub const NANOS_PER_MICROS: u64 = 1_000;
    /// Nanoseconds per millisecond (`1_000_000`).
    pub const NANOS_PER_MILLIS: u64 = 1_000_000;
    /// Nanoseconds per second (`1_000_000_000`).
    pub const NANOS_PER_SEC: u64 = 1_000_000_000;

    /// Saturating forward advance by `delta_ns` nanoseconds.
    #[must_use]
    pub const fn saturating_add_ns(self, delta_ns: u64) -> Self {
        Self(self.0.saturating_add(delta_ns))
    }

    /// Saturating elapsed nanoseconds since `earlier`.
    #[must_use]
    pub const fn saturating_duration_since(self, earlier: Self) -> u64 {
        self.0.saturating_sub(earlier.0)
    }
}

/// Tri-timestamp provenance distinguishing venue match time, wire arrival, and strategy wakeup.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct EventTimestamps {
    /// Exchange matching-engine timestamp carried in the market feed payload.
    pub ts_event: UnixNanos,
    /// NIC or feed-handler ingestion timestamp on wire arrival.
    pub ts_wire: UnixNanos,
    /// Strategy or OMS event-loop processing timestamp.
    pub ts_local: UnixNanos,
}

/// Zero-overhead clock contract shared by backtest replay, paper venues, and live runtimes.
pub trait Clock {
    /// Returns the current timestamp in nanoseconds.
    fn now_ns(&self) -> UnixNanos;
}

/// Deterministic discrete-event simulation clock controlled by the replay scheduler.
#[derive(Debug, Clone, Default)]
pub struct SimClock {
    current: UnixNanos,
}

impl SimClock {
    /// Creates a [`SimClock`] initialized at `initial`.
    #[must_use]
    pub const fn new(initial: UnixNanos) -> Self {
        Self { current: initial }
    }

    /// Advances the clock monotonically to `next` (ignoring backward jumps).
    pub fn advance_to(&mut self, next: UnixNanos) {
        if next > self.current {
            self.current = next;
        }
    }
}

impl Clock for SimClock {
    fn now_ns(&self) -> UnixNanos {
        self.current
    }
}

/// Explicit caller-driven clock useful in deterministic unit and WASM integration tests.
#[derive(Debug, Clone, Default)]
pub struct ManualClock {
    current: UnixNanos,
}

impl ManualClock {
    /// Creates a [`ManualClock`] at `initial`.
    #[must_use]
    pub const fn new(initial: UnixNanos) -> Self {
        Self { current: initial }
    }

    /// Sets the current timestamp to `ts`.
    pub fn set(&mut self, ts: UnixNanos) {
        self.current = ts;
    }
}

impl Clock for ManualClock {
    fn now_ns(&self) -> UnixNanos {
        self.current
    }
}
