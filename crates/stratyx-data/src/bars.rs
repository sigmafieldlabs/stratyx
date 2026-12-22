//! Classic and López de Prado information-driven (`Imbalance` & `Run`) bar aggregators (`DA01`).

use serde::{Deserialize, Serialize};
use stratyx_core::{LotQty, PriceTicks, Side, SymbolId, UnixNanos};

/// Canonical trade print input consumed by [`BarAggregator`] and [`resample_trades`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct TradeTick {
    /// Trade execution timestamp in nanoseconds.
    pub timestamp_ns: UnixNanos,
    /// Trade price in integer ticks.
    pub price: PriceTicks,
    /// Trade volume in integer lots (`> 0`).
    pub qty: LotQty,
    /// Aggressor side (`Buy` or `Sell`).
    pub aggressor_side: Side,
}

/// Completed OHLCV + VWAP-numerator + signed-volume microstructure bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Bar {
    /// Instrument symbol.
    pub symbol: SymbolId,
    /// Bar open timestamp.
    pub open_ns: UnixNanos,
    /// Bar close timestamp.
    pub close_ns: UnixNanos,
    /// First print price in ticks.
    pub open: PriceTicks,
    /// Maximum print price in ticks.
    pub high: PriceTicks,
    /// Minimum print price in ticks.
    pub low: PriceTicks,
    /// Last print price in ticks.
    pub close: PriceTicks,
    /// Total traded volume in lots.
    pub volume: LotQty,
    /// Net buyer-initiated minus seller-initiated volume in lots.
    pub signed_volume: LotQty,
    /// Exact `sum(price_ticks * lot_qty)` numerator enabling exact bar VWAP (`vwap_ticks()`).
    pub tick_lot_notional: i128,
    /// Number of constituent trade prints.
    pub trade_count: u32,
}

impl Bar {
    /// Volume-weighted average price (`VWAP`) across constituent prints in tick units.
    #[must_use]
    pub fn vwap_ticks(&self) -> f64 {
        if self.volume.0 <= 0 {
            self.close.0 as f64
        } else {
            (self.tick_lot_notional as f64) / (self.volume.0 as f64)
        }
    }
}

/// Sampling clock determining when a streaming [`BarAggregator`] seals a [`Bar`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum BarSpec {
    /// Fixed wall/event-clock interval in nanoseconds.
    Time {
        /// Bar width in nanoseconds.
        interval_ns: u64,
    },
    /// Fixed number of constituent trade prints.
    Tick {
        /// Prints per bar.
        trades_per_bar: u32,
    },
    /// Fixed cumulative traded volume in lots.
    Volume {
        /// Target lot volume per bar.
        lots_per_bar: LotQty,
    },
    /// Fixed cumulative tick-times-lot notional proxy.
    Dollar {
        /// Target `price_ticks * lot_qty` accumulator threshold.
        tick_lots_per_bar: i128,
    },
    /// Tick-sign imbalance bar sealing when $|\sum b_t| \ge \theta_T$.
    TickImbalance {
        /// Absolute signed trade-count threshold.
        abs_tick_imbalance: u32,
    },
    /// Volume-imbalance bar sealing when $|\sum b_t v_t| \ge \theta_V$.
    VolumeImbalance {
        /// Absolute signed lot-volume imbalance threshold.
        abs_volume_imbalance: LotQty,
    },
    /// Dollar-imbalance bar sealing when $|\sum b_t p_t v_t| \ge \theta_D$.
    DollarImbalance {
        /// Absolute signed `price_ticks * lot_qty` imbalance threshold.
        abs_dollar_imbalance: i128,
    },
    /// Tick-run bar sealing when $\max(\text{buy\_ticks}, \text{sell\_ticks}) \ge \theta_{\text{run}}$.
    TickRun {
        /// One-sided directional run count threshold.
        run_trades_threshold: u32,
    },
    /// Volume-run bar sealing when $\max(V_{\text{buy}}, V_{\text{sell}}) \ge \theta_{V,\text{run}}$.
    VolumeRun {
        /// One-sided directional lot-volume threshold.
        run_lots_threshold: LotQty,
    },
}

/// Streaming allocation-free trade-to-bar aggregator supporting all 9 [`BarSpec`] clocks.
#[derive(Debug, Clone)]
pub struct BarAggregator {
    symbol: SymbolId,
    spec: BarSpec,
    in_progress: Option<Bar>,
    signed_notional: i128,
    tick_imbalance: i64,
    buy_trades: u32,
    sell_trades: u32,
    buy_volume: i64,
    sell_volume: i64,
}

impl BarAggregator {
    /// Creates a new [`BarAggregator`] for `symbol` and `spec`.
    #[must_use]
    pub const fn new(symbol: SymbolId, spec: BarSpec) -> Self {
        Self {
            symbol,
            spec,
            in_progress: None,
            signed_notional: 0,
            tick_imbalance: 0,
            buy_trades: 0,
            sell_trades: 0,
            buy_volume: 0,
            sell_volume: 0,
        }
    }

    fn reset_accumulators(&mut self) {
        self.signed_notional = 0;
        self.tick_imbalance = 0;
        self.buy_trades = 0;
        self.sell_trades = 0;
        self.buy_volume = 0;
        self.sell_volume = 0;
    }

    /// Ingests a single trade print and returns `Some(Bar)` whenever the sampling threshold seals.
    pub fn on_trade(
        &mut self,
        ts: UnixNanos,
        price: PriceTicks,
        qty: LotQty,
        aggressor_side: Side,
    ) -> Option<Bar> {
        if qty.0 <= 0 {
            return None;
        }
        let sign = aggressor_side.sign();
        let signed_qty = LotQty(qty.0.saturating_mul(sign));
        let notional = i128::from(price.0).saturating_mul(i128::from(qty.0));

        if self.in_progress.is_none() {
            self.reset_accumulators();
            self.in_progress = Some(Bar {
                symbol: self.symbol,
                open_ns: ts,
                close_ns: ts,
                open: price,
                high: price,
                low: price,
                close: price,
                volume: qty,
                signed_volume: signed_qty,
                tick_lot_notional: notional,
                trade_count: 1,
            });
        } else if let Some(b) = &mut self.in_progress {
            b.close_ns = ts;
            if price > b.high {
                b.high = price;
            }
            if price < b.low {
                b.low = price;
            }
            b.close = price;
            b.volume = LotQty(b.volume.0.saturating_add(qty.0));
            b.signed_volume = LotQty(b.signed_volume.0.saturating_add(signed_qty.0));
            b.tick_lot_notional = b.tick_lot_notional.saturating_add(notional);
            b.trade_count = b.trade_count.saturating_add(1);
        }

        self.signed_notional = self
            .signed_notional
            .saturating_add(notional.saturating_mul(i128::from(sign)));
        self.tick_imbalance = self.tick_imbalance.saturating_add(sign);
        match aggressor_side {
            Side::Buy => {
                self.buy_trades = self.buy_trades.saturating_add(1);
                self.buy_volume = self.buy_volume.saturating_add(qty.0);
            }
            Side::Sell => {
                self.sell_trades = self.sell_trades.saturating_add(1);
                self.sell_volume = self.sell_volume.saturating_add(qty.0);
            }
        }

        let bar = self.in_progress.as_ref()?;
        let should_seal = match self.spec {
            BarSpec::Time { interval_ns } => {
                bar.close_ns.saturating_duration_since(bar.open_ns) >= interval_ns
            }
            BarSpec::Tick { trades_per_bar } => bar.trade_count >= trades_per_bar,
            BarSpec::Volume { lots_per_bar } => bar.volume >= lots_per_bar,
            BarSpec::Dollar { tick_lots_per_bar } => bar.tick_lot_notional >= tick_lots_per_bar,
            BarSpec::TickImbalance { abs_tick_imbalance } => {
                self.tick_imbalance.unsigned_abs() >= u64::from(abs_tick_imbalance)
            }
            BarSpec::VolumeImbalance {
                abs_volume_imbalance,
            } => bar.signed_volume.0.saturating_abs() >= abs_volume_imbalance.0,
            BarSpec::DollarImbalance {
                abs_dollar_imbalance,
            } => self.signed_notional.unsigned_abs() >= abs_dollar_imbalance.unsigned_abs(),
            BarSpec::TickRun {
                run_trades_threshold,
            } => self.buy_trades.max(self.sell_trades) >= run_trades_threshold,
            BarSpec::VolumeRun { run_lots_threshold } => {
                self.buy_volume.max(self.sell_volume) >= run_lots_threshold.0
            }
        };

        if should_seal {
            self.in_progress.take()
        } else {
            None
        }
    }

    /// Flushes any trailing unsealed partial bar at end-of-session.
    pub fn flush_partial(&mut self) -> Option<Bar> {
        self.in_progress.take()
    }
}

/// Resamples a slice of [`TradeTick`] prints into completed [`Bar`]s using `spec`.
#[must_use]
pub fn resample_trades(
    symbol: SymbolId,
    trades: &[TradeTick],
    spec: BarSpec,
    flush_trailing: bool,
) -> Vec<Bar> {
    let mut agg = BarAggregator::new(symbol, spec);
    let mut out = Vec::new();
    for t in trades {
        if let Some(bar) = agg.on_trade(t.timestamp_ns, t.price, t.qty, t.aggressor_side) {
            out.push(bar);
        }
    }
    if flush_trailing && let Some(tail) = agg.flush_partial() {
        out.push(tail);
    }
    out
}
