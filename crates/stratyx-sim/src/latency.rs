//! Asymmetric market-data wire latency vs. outbound order-entry and exchange-ack latencies,
//! including deterministic `SplitMix64` jitter sampling.

use serde::{Deserialize, Serialize};

/// Deterministic zero-dependency 64-bit pseudo-random generator (`SplitMix64`) ensuring identical
/// jitter sequences across native multi-core and `wasm32` builds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeterministicRng {
    state: u64,
}

impl DeterministicRng {
    /// Seeds a [`DeterministicRng`].
    #[must_use]
    pub const fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    /// Generates the next uniform `u64`.
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform sample in `[0.0, 1.0)`.
    pub fn next_f64(&mut self) -> f64 {
        ((self.next_u64() >> 11) as f64) * (1.0 / ((1_u64 << 53) as f64))
    }
}

/// Asymmetric one-way wire latencies separating exchange reference frame from strategy frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct LatencyProfile {
    /// Market-data feed propagation delay from matching engine to strategy (`ns`).
    pub market_data_delay_ns: u64,
    /// Outbound order/cancel wire + gateway validation delay from strategy to matching engine (`ns`).
    pub order_entry_delay_ns: u64,
    /// Execution-report / `CancelReject` return delay from matching engine back to strategy (`ns`).
    pub order_ack_delay_ns: u64,
    /// Maximum uniform positive jitter added to outbound/ack legs (`ns`, `0` = deterministic constant).
    pub max_jitter_ns: u64,
}

impl LatencyProfile {
    /// Zero-latency idealized profile (useful solely for unit-testing matching invariants).
    pub const ZERO: Self = Self {
        market_data_delay_ns: 0,
        order_entry_delay_ns: 0,
        order_ack_delay_ns: 0,
        max_jitter_ns: 0,
    };

    /// Co-located Fiber / Cross-Connect HFT profile (`15µs` feed, `25µs` entry, `20µs` ack).
    #[must_use]
    pub const fn colocated_micros() -> Self {
        Self {
            market_data_delay_ns: 15_000,
            order_entry_delay_ns: 25_000,
            order_ack_delay_ns: 20_000,
            max_jitter_ns: 5_000,
        }
    }

    /// Cloud / Retail-Pro Internet API profile (`2.5ms` feed, `4.0ms` entry, `3.0ms` ack).
    #[must_use]
    pub const fn cloud_millis() -> Self {
        Self {
            market_data_delay_ns: 2_500_000,
            order_entry_delay_ns: 4_000_000,
            order_ack_delay_ns: 3_000_000,
            max_jitter_ns: 500_000,
        }
    }

    /// Samples outbound order-entry wire delay using `rng`.
    pub fn sample_entry_delay(&self, rng: &mut DeterministicRng) -> u64 {
        let jitter = if self.max_jitter_ns == 0 {
            0
        } else {
            rng.next_u64() % (self.max_jitter_ns + 1)
        };
        self.order_entry_delay_ns.saturating_add(jitter)
    }

    /// Samples inbound ack wire delay using `rng`.
    pub fn sample_ack_delay(&self, rng: &mut DeterministicRng) -> u64 {
        let jitter = if self.max_jitter_ns == 0 {
            0
        } else {
            rng.next_u64() % (self.max_jitter_ns + 1)
        };
        self.order_ack_delay_ns.saturating_add(jitter)
    }
}
