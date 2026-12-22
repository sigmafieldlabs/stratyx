//! Lock-free bounded ring event bus (`SpscEventBus` backed by `crossbeam_queue::ArrayQueue`) and
//! version-stamped shared snapshot cell (`LatestSnapshotCell`) under `unsafe_code = "forbid"` (`U6`).

use std::sync::{Arc, RwLock};

use crossbeam_queue::ArrayQueue;
use stratyx_core::{Error, Result};

/// Lock-free bounded ring buffer connecting async feed/gateway I/O producers to the deterministic
/// single-writer strategy and risk loop without mutex contention (`U6`).
#[derive(Debug)]
pub struct SpscEventBus<T> {
    queue: Arc<ArrayQueue<T>>,
}

impl<T> Clone for SpscEventBus<T> {
    fn clone(&self) -> Self {
        Self {
            queue: Arc::clone(&self.queue),
        }
    }
}

impl<T> SpscEventBus<T> {
    /// Pre-allocates a lock-free bounded [`SpscEventBus`] holding up to `capacity` in-flight items.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `capacity == 0`.
    pub fn with_capacity(capacity: usize) -> Result<Self> {
        if capacity == 0 {
            return Err(Error::invalid("event_bus.capacity", "must be >= 1"));
        }
        Ok(Self {
            queue: Arc::new(ArrayQueue::new(capacity)),
        })
    }

    /// Fixed maximum queue capacity.
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.queue.capacity()
    }

    /// Current queued item count.
    #[must_use]
    pub fn len(&self) -> usize {
        self.queue.len()
    }

    /// Returns `true` when no items are queued.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.queue.is_empty()
    }

    /// Attempts to enqueue `item` lock-free without blocking; returns `Err(item)` on backpressure
    /// when full.
    ///
    /// # Errors
    ///
    /// Returns `Err(item)` if the ring buffer is at capacity.
    pub fn try_push(&self, item: T) -> std::result::Result<(), T> {
        self.queue.push(item)
    }

    /// Pops the oldest queued item in FIFO order lock-free without blocking.
    #[must_use]
    pub fn try_pop(&self) -> Option<T> {
        self.queue.pop()
    }
}

/// Version-stamped shared snapshot cell (`SeqLock` equivalent under `unsafe_code = "forbid"`)
/// publishing latest `TopOfBook` or portfolio `Greeks` across threads with monotonic version IDs.
#[derive(Debug)]
pub struct LatestSnapshotCell<T: Copy> {
    inner: Arc<RwLock<(u64, T)>>,
}

impl<T: Copy> Clone for LatestSnapshotCell<T> {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
        }
    }
}

impl<T: Copy> LatestSnapshotCell<T> {
    /// Creates a [`LatestSnapshotCell`] initialized to `initial` at version `0`.
    #[must_use]
    pub fn new(initial: T) -> Self {
        Self {
            inner: Arc::new(RwLock::new((0, initial))),
        }
    }

    /// Publishes `next` and increments the monotonic snapshot sequence version.
    pub fn publish(&self, next: T) -> u64 {
        if let Ok(mut guard) = self.inner.write() {
            let next_ver = guard.0.saturating_add(1);
            *guard = (next_ver, next);
            next_ver
        } else {
            0
        }
    }

    /// Reads `(version, snapshot)` atomically.
    #[must_use]
    pub fn load(&self) -> Option<(u64, T)> {
        self.inner.read().ok().map(|g| *g)
    }
}
