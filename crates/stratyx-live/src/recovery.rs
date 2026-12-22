//! A/B multicast sequence deduplication and snapshot + queued-delta order-book recovery (`LV01`).

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};
use stratyx_book::{BookEvent, L2Book};
use stratyx_core::{Error, LotQty, PriceTicks, Result, Side};

/// Synchronization lifecycle of a live WebSocket or UDP multicast order book.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum SnapshotSyncState {
    /// Initial state before delta buffering begins.
    Unsynced,
    /// Queuing incremental delta packets while awaiting an out-of-band REST/TCP book snapshot.
    BufferingDeltas,
    /// Snapshot applied and contiguous delta sequence numbers verified in real time.
    Synchronized,
    /// Dropped packet gap detected; strategy quoting paused while re-requesting snapshot.
    GapDetected,
}

/// Classification of an arriving sequenced market-data packet across redundant A/B lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SequenceDecision {
    /// Exact expected next sequence number (`expected_seq`); process immediately.
    AcceptInOrder,
    /// Duplicate packet already processed on the faster A/B sibling line; discard silently.
    DropDuplicate,
    /// Sequence jumped forward (`incoming_seq > expected_seq`), exposing dropped packets.
    GapDetected {
        /// Expected sequence number.
        expected: u64,
        /// Observed incoming sequence number.
        observed: u64,
    },
}

/// Deterministic A/B feed sequence arbiter and gap detector.
#[derive(Debug, Clone)]
pub struct SequenceGapDetector {
    expected_next: Option<u64>,
    state: SnapshotSyncState,
}

impl Default for SequenceGapDetector {
    fn default() -> Self {
        Self::new()
    }
}

impl SequenceGapDetector {
    /// Creates an unsynchronized [`SequenceGapDetector`].
    #[must_use]
    pub const fn new() -> Self {
        Self {
            expected_next: None,
            state: SnapshotSyncState::Unsynced,
        }
    }

    /// Current synchronization state.
    #[must_use]
    pub const fn state(&self) -> SnapshotSyncState {
        self.state
    }

    /// Anchors sequence expectation after applying an authoritative book snapshot at `snapshot_seq`.
    pub fn on_snapshot_applied(&mut self, snapshot_seq: u64) {
        self.expected_next = Some(snapshot_seq.saturating_add(1));
        self.state = SnapshotSyncState::Synchronized;
    }

    /// Arbitrates an arriving packet with `seq`.
    pub fn on_packet(&mut self, seq: u64) -> SequenceDecision {
        match self.expected_next {
            None => {
                self.expected_next = Some(seq.saturating_add(1));
                self.state = SnapshotSyncState::Synchronized;
                SequenceDecision::AcceptInOrder
            }
            Some(exp) if seq < exp => SequenceDecision::DropDuplicate,
            Some(exp) if seq == exp => {
                self.expected_next = Some(exp.saturating_add(1));
                SequenceDecision::AcceptInOrder
            }
            Some(exp) => {
                self.state = SnapshotSyncState::GapDetected;
                SequenceDecision::GapDetected {
                    expected: exp,
                    observed: seq,
                }
            }
        }
    }
}

#[derive(Debug, Clone)]
struct QueuedBookDelta {
    first_update_id: u64,
    final_update_id: u64,
    event: BookEvent,
}

/// Exchange-grade `Snapshot + Queued-Delta` [`L2Book`] synchronizer handling both single-sequence
/// feeds (`ITCH` / `DBN`) and range-sequence WebSocket feeds (`Binance` `U..=u`, `Deribit` `prev_change_id`).
#[derive(Debug, Clone)]
pub struct SnapshotDeltaSynchronizer {
    max_buffer: usize,
    state: SnapshotSyncState,
    last_applied_seq: u64,
    buffered: VecDeque<QueuedBookDelta>,
}

impl SnapshotDeltaSynchronizer {
    /// Creates a [`SnapshotDeltaSynchronizer`] entering [`SnapshotSyncState::BufferingDeltas`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `max_buffer == 0`.
    pub fn new(max_buffer: usize) -> Result<Self> {
        if max_buffer == 0 {
            return Err(Error::invalid("snapshot_sync.max_buffer", "must be >= 1"));
        }
        Ok(Self {
            max_buffer,
            state: SnapshotSyncState::BufferingDeltas,
            last_applied_seq: 0,
            buffered: VecDeque::with_capacity(max_buffer.min(256)),
        })
    }

    /// Current book synchronization lifecycle state.
    #[must_use]
    pub const fn state(&self) -> SnapshotSyncState {
        self.state
    }

    /// Last contiguous update ID applied to the book.
    #[must_use]
    pub const fn last_applied_seq(&self) -> u64 {
        self.last_applied_seq
    }

    /// Resets into [`SnapshotSyncState::BufferingDeltas`] after a sequence gap so a fresh snapshot
    /// can be requested while queuing incoming deltas.
    pub fn begin_resync(&mut self) {
        self.buffered.clear();
        self.state = SnapshotSyncState::BufferingDeltas;
    }

    /// Ingests an incremental [`BookEvent`] spanning `[first_update_id, final_update_id]`.
    ///
    /// During `BufferingDeltas`, queues the delta; during `Synchronized`, verifies contiguity and
    /// applies immediately to `book`.
    pub fn on_delta(
        &mut self,
        book: &mut L2Book,
        first_update_id: u64,
        final_update_id: u64,
        event: BookEvent,
    ) -> SnapshotSyncState {
        match self.state {
            SnapshotSyncState::Unsynced | SnapshotSyncState::BufferingDeltas => {
                self.state = SnapshotSyncState::BufferingDeltas;
                if self.buffered.len() >= self.max_buffer {
                    let _ = self.buffered.pop_front();
                }
                self.buffered.push_back(QueuedBookDelta {
                    first_update_id,
                    final_update_id,
                    event,
                });
                self.state
            }
            SnapshotSyncState::Synchronized => {
                if final_update_id <= self.last_applied_seq {
                    return self.state;
                }
                let expected = self.last_applied_seq.saturating_add(1);
                if first_update_id > expected {
                    self.state = SnapshotSyncState::GapDetected;
                    return self.state;
                }
                apply_l2_event(book, &event);
                self.last_applied_seq = final_update_id;
                self.state
            }
            SnapshotSyncState::GapDetected => SnapshotSyncState::GapDetected,
        }
    }

    /// Applies an authoritative REST/TCP order-book snapshot at `snapshot_seq` and replays all
    /// queued deltas with `final_update_id > snapshot_seq`.
    pub fn apply_snapshot(
        &mut self,
        book: &mut L2Book,
        snapshot_seq: u64,
        bids: &[(PriceTicks, LotQty)],
        asks: &[(PriceTicks, LotQty)],
    ) -> SnapshotSyncState {
        book.clear();
        for &(px, qty) in bids {
            book.set_level(Side::Buy, px, qty, u32::from(qty.0 > 0));
        }
        for &(px, qty) in asks {
            book.set_level(Side::Sell, px, qty, u32::from(qty.0 > 0));
        }
        self.last_applied_seq = snapshot_seq;

        let mut bridged = false;
        while let Some(delta) = self.buffered.pop_front() {
            if delta.final_update_id <= snapshot_seq {
                continue;
            }
            let expected = self.last_applied_seq.saturating_add(1);
            if !bridged {
                if delta.first_update_id > expected {
                    self.state = SnapshotSyncState::GapDetected;
                    self.buffered.clear();
                    return self.state;
                }
                bridged = true;
            } else if delta.first_update_id > expected {
                self.state = SnapshotSyncState::GapDetected;
                self.buffered.clear();
                return self.state;
            }
            apply_l2_event(book, &delta.event);
            self.last_applied_seq = delta.final_update_id;
        }

        self.state = SnapshotSyncState::Synchronized;
        self.state
    }
}

fn apply_l2_event(book: &mut L2Book, event: &BookEvent) {
    match *event {
        BookEvent::UpdateLevel {
            side,
            price,
            total_qty,
            order_count,
            ..
        } => {
            book.set_level(side, price, total_qty, order_count);
        }
        BookEvent::Clear { .. } => book.clear(),
        BookEvent::AddOrder { .. }
        | BookEvent::CancelOrder { .. }
        | BookEvent::ExecuteOrder { .. } => {}
    }
}
