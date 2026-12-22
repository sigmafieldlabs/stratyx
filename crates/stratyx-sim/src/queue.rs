//! Passive resting-order queue-position tracking (`(qty_ahead, qty_behind)`) eliminating the
//! optimistic "touch-equals-fill" backtesting illusion.

use serde::{Deserialize, Serialize};
use stratyx_core::LotQty;

/// Cancellation-attribution model governing how L2 depth decreases deplete `qty_ahead` vs `qty_behind`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum QueueDepletionModel {
    /// Exact order-ID FIFO tracking on full L3 (`ITCH 5.0` / `Databento MBO`) feeds.
    ExactL3Fifo,
    /// Conservative L2 lower bound: all non-trade cancellations occur *behind* our order first.
    PessimisticL2,
    /// Proportional L2 attribution: cancellations split in proportion to `qty_ahead / total_level_qty`.
    LinearL2,
    /// `hftbacktest`-style power-law queue cancellation weight $w(x) = x^\alpha$.
    PowerLawL2 {
        /// Power-law exponent (`> 0.0`; larger values concentrate cancels near the tail).
        exponent: f64,
    },
}

/// Queue state of a simulated passive resting order at a single price level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct RestingQueuePosition {
    /// Estimated resting volume strictly ahead of our order in FIFO priority.
    pub qty_ahead: LotQty,
    /// Our own remaining unfilled resting quantity.
    pub our_leaves_qty: LotQty,
    /// Estimated resting volume behind our order at the same price level.
    pub qty_behind: LotQty,
}

impl RestingQueuePosition {
    /// Applies a passive trade print of `traded_qty` at our price level and returns our filled lots.
    pub fn on_level_trade(&mut self, traded_qty: LotQty) -> LotQty {
        if traded_qty.0 <= 0 || self.our_leaves_qty.0 <= 0 {
            return LotQty::ZERO;
        }
        let absorbed_ahead = traded_qty.0.min(self.qty_ahead.0);
        self.qty_ahead.0 -= absorbed_ahead;
        let residual = traded_qty.0 - absorbed_ahead;
        let our_fill = residual.min(self.our_leaves_qty.0);
        self.our_leaves_qty.0 -= our_fill;
        LotQty(our_fill)
    }

    /// Applies an L2 non-trade level size reduction `canceled_qty` under `model`.
    pub fn on_l2_cancel(&mut self, canceled_qty: LotQty, model: QueueDepletionModel) {
        if canceled_qty.0 <= 0 {
            return;
        }
        match model {
            QueueDepletionModel::ExactL3Fifo | QueueDepletionModel::PessimisticL2 => {
                let from_behind = canceled_qty.0.min(self.qty_behind.0);
                self.qty_behind.0 -= from_behind;
                let rem = canceled_qty.0 - from_behind;
                self.qty_ahead.0 = (self.qty_ahead.0 - rem).max(0);
            }
            QueueDepletionModel::LinearL2 => {
                let peer_total = self.qty_ahead.0.saturating_add(self.qty_behind.0);
                if peer_total <= 0 {
                    return;
                }
                let share_ahead = (self.qty_ahead.0 as f64) / (peer_total as f64);
                let cut_ahead = libm::floor((canceled_qty.0 as f64) * share_ahead) as i64;
                let actual_ahead = cut_ahead.min(self.qty_ahead.0);
                self.qty_ahead.0 -= actual_ahead;
                let rem = canceled_qty.0 - actual_ahead;
                self.qty_behind.0 = (self.qty_behind.0 - rem).max(0);
            }
            QueueDepletionModel::PowerLawL2 { exponent } => {
                let a = (self.qty_ahead.0.max(0) as f64) + 1.0;
                let b = (self.qty_behind.0.max(0) as f64) + 1.0;
                let wa = libm::pow(a, exponent.max(0.1));
                let wb = libm::pow(b, exponent.max(0.1));
                let share_ahead = wa / (wa + wb);
                let cut_ahead = libm::floor((canceled_qty.0 as f64) * share_ahead) as i64;
                let actual_ahead = cut_ahead.min(self.qty_ahead.0);
                self.qty_ahead.0 -= actual_ahead;
                let rem = canceled_qty.0 - actual_ahead;
                self.qty_behind.0 = (self.qty_behind.0 - rem).max(0);
            }
        }
    }
}
