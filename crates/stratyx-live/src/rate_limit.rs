//! Deterministic nanosecond token-bucket order and message rate limiter.

use stratyx_core::{Error, Result, UnixNanos};

/// Allocation-free continuous-refill token-bucket rate limiter protecting venue message budgets.
#[derive(Debug, Clone, Copy)]
pub struct OrderRateLimiter {
    capacity: f64,
    refill_per_sec: f64,
    tokens: f64,
    last_refill: UnixNanos,
}

impl OrderRateLimiter {
    /// Constructs a full token bucket with `capacity` burst tokens and `refill_per_sec` rate.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `capacity < 1.0` or `refill_per_sec <= 0.0`.
    pub fn new(capacity: f64, refill_per_sec: f64, now_ns: UnixNanos) -> Result<Self> {
        if !(capacity >= 1.0 && refill_per_sec > 0.0) {
            return Err(Error::invalid(
                "rate_limiter",
                "requires capacity >= 1.0 and refill_per_sec > 0.0",
            ));
        }
        Ok(Self {
            capacity,
            refill_per_sec,
            tokens: capacity,
            last_refill: now_ns,
        })
    }

    /// Attempts to consume `cost` tokens at `now_ns`, returning `true` when permitted.
    pub fn try_acquire(&mut self, now_ns: UnixNanos, cost: f64) -> bool {
        let dt_sec = (now_ns.saturating_duration_since(self.last_refill) as f64) * 1e-9;
        if dt_sec > 0.0 {
            self.tokens = (self.tokens + dt_sec * self.refill_per_sec).min(self.capacity);
            self.last_refill = now_ns;
        }
        if self.tokens >= cost {
            self.tokens -= cost;
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use stratyx_core::{Result, UnixNanos};

    use crate::{OrderRateLimiter, SequenceDecision, SequenceGapDetector, SnapshotSyncState};

    #[test]
    fn sequence_arbiter_deduplicates_ab_lines_and_flags_packet_gaps() {
        let mut det = SequenceGapDetector::new();
        det.on_snapshot_applied(100);
        assert_eq!(det.on_packet(99), SequenceDecision::DropDuplicate);
        assert_eq!(det.on_packet(101), SequenceDecision::AcceptInOrder);
        assert_eq!(det.on_packet(101), SequenceDecision::DropDuplicate);
        assert_eq!(
            det.on_packet(105),
            SequenceDecision::GapDetected {
                expected: 102,
                observed: 105,
            }
        );
        assert_eq!(det.state(), SnapshotSyncState::GapDetected);
    }

    #[test]
    fn token_bucket_rate_limiter_throttles_bursts_and_refills() -> Result<()> {
        let mut rl = OrderRateLimiter::new(2.0, 10.0, UnixNanos(0))?;
        assert!(rl.try_acquire(UnixNanos(0), 1.0));
        assert!(rl.try_acquire(UnixNanos(0), 1.0));
        assert!(!rl.try_acquire(UnixNanos(0), 1.0));
        // After 100ms (0.1s * 10/s = +1.0 token), one order is permitted again
        assert!(rl.try_acquire(UnixNanos(100_000_000), 1.0));
        Ok(())
    }
}
