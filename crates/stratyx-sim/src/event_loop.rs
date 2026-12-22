//! Deterministic min-heap nanosecond scheduler and multi-asset columnar vectorised backtester (`SM01`).

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use serde::{Deserialize, Serialize};
use stratyx_core::{Bps, Clock, Error, Result, SimClock, UnixNanos};

/// Configuration for fast columnar vectorised parameter sweeps (`VectorSweepEngine`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct VectorBacktestConfig {
    /// Initial portfolio equity in quote currency.
    pub initial_equity: f64,
    /// Proportional half-spread + fee cost in tenths-of-bps.
    pub linear_cost_bps: Bps,
    /// Square-root market-impact Y-coefficient ($\Delta P / \sigma = Y \sqrt{Q / V}$).
    pub sqrt_impact_coeff: f64,
}

/// Multi-asset panel backtest specification with proportional fees, square-root impact, and borrow/carry (`SM01`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct MultiAssetVectorBacktest {
    /// Initial portfolio equity (`> 0`).
    pub initial_equity: f64,
    /// Annualization periods per year (`252.0` daily, `252.0 * 6.5` hourly, `365.0` crypto).
    pub periods_per_year: f64,
    /// Proportional half-spread + commission cost (`Bps`).
    pub linear_cost_bps: Bps,
    /// Square-root impact multiplier $Y \ge 0$.
    pub sqrt_impact_y: f64,
    /// Per-asset daily/period volatility $\sigma_i$ (length `n_assets`).
    pub asset_volatilities: Vec<f64>,
    /// Per-asset period Average Dollar Volume (`ADV_i > 0`, length `n_assets`).
    pub asset_adv_notional: Vec<f64>,
    /// Per-period short borrow / perp funding rate per asset (positive = cost on short or long carry).
    pub carry_cost_per_period: Vec<f64>,
}

/// Comprehensive performance & cost output of [`run_multi_asset_backtest`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct MultiAssetBacktestResult {
    /// Period-end equity trajectory (length `n_periods + 1`, anchored at `initial_equity`).
    pub equity_curve: Vec<f64>,
    /// Net period arithmetic returns (length `n_periods`).
    pub net_returns: Vec<f64>,
    /// Gross period returns prior to transaction and impact costs.
    pub gross_returns: Vec<f64>,
    /// Cumulative transaction + market-impact cost in quote currency.
    pub total_cost_cash: f64,
    /// Mean one-way portfolio turnover per period.
    pub mean_turnover: f64,
    /// Annualized net Sharpe Ratio.
    pub annualized_sharpe: f64,
    /// Maximum peak-to-trough percentage drawdown (`[0.0, 100.0]`).
    pub max_drawdown_pct: f64,
}

/// Runs a multi-asset panel backtest over `n_periods × n_assets` row-major `target_weights` and
/// `asset_returns` matrices.
///
/// # Errors
///
/// Returns [`Error::Validation`] if dimensions mismatch or `initial_equity <= 0`.
pub fn run_multi_asset_backtest(
    spec: &MultiAssetVectorBacktest,
    n_periods: usize,
    n_assets: usize,
    target_weights: &[f64],
    asset_returns: &[f64],
) -> Result<MultiAssetBacktestResult> {
    if !(spec.initial_equity > 0.0 && spec.periods_per_year > 0.0) {
        return Err(Error::invalid(
            "vector_bt.equity",
            "initial_equity and periods_per_year must be > 0",
        ));
    }
    if n_periods == 0 || n_assets == 0 {
        return Err(Error::invalid(
            "vector_bt.shape",
            "n_periods and n_assets must be >= 1",
        ));
    }
    let expected_len = n_periods.saturating_mul(n_assets);
    if target_weights.len() != expected_len || asset_returns.len() != expected_len {
        return Err(Error::invalid(
            "vector_bt.matrices",
            "target_weights and asset_returns must have length n_periods * n_assets",
        ));
    }
    if spec.asset_volatilities.len() != n_assets
        || spec.asset_adv_notional.len() != n_assets
        || spec.carry_cost_per_period.len() != n_assets
    {
        return Err(Error::invalid(
            "vector_bt.asset_params",
            "asset_volatilities, asset_adv_notional, and carry_cost_per_period must have length n_assets",
        ));
    }

    let lin_rate = spec.linear_cost_bps.as_fraction();
    let mut prev_w = vec![0.0_f64; n_assets];
    let mut equity = spec.initial_equity;
    let mut peak = equity;
    let mut max_dd = 0.0_f64;
    let mut total_cost_cash = 0.0_f64;
    let mut total_turnover = 0.0_f64;

    let mut equity_curve = Vec::with_capacity(n_periods + 1);
    let mut net_returns = Vec::with_capacity(n_periods);
    let mut gross_returns = Vec::with_capacity(n_periods);
    equity_curve.push(equity);

    for t in 0..n_periods {
        let row = t * n_assets;
        let mut gross_r = 0.0_f64;
        let mut cost_r = 0.0_f64;
        let mut step_turnover = 0.0_f64;

        for i in 0..n_assets {
            let w = target_weights[row + i];
            let r = asset_returns[row + i];
            let dw = (w - prev_w[i]).abs();
            step_turnover += dw;
            gross_r += w * r;

            let trade_notional = dw * equity;
            let adv = spec.asset_adv_notional[i].max(1.0);
            let impact_frac = spec.sqrt_impact_y
                * spec.asset_volatilities[i].max(0.0)
                * libm::sqrt(trade_notional / adv);
            let carry_frac = w.abs() * spec.carry_cost_per_period[i];
            cost_r += dw * (lin_rate + impact_frac) + carry_frac;
            prev_w[i] = w;
        }

        total_turnover += 0.5 * step_turnover;
        total_cost_cash += cost_r * equity;
        let net_r = gross_r - cost_r;
        equity = (equity * (1.0 + net_r)).max(0.0);
        peak = peak.max(equity);
        if peak > 0.0 {
            max_dd = max_dd.max(((peak - equity) / peak) * 100.0);
        }

        gross_returns.push(gross_r);
        net_returns.push(net_r);
        equity_curve.push(equity);
    }

    let n_f = n_periods as f64;
    let mean_r = net_returns.iter().sum::<f64>() / n_f;
    let var_r = if n_periods > 1 {
        net_returns
            .iter()
            .map(|r| (r - mean_r) * (r - mean_r))
            .sum::<f64>()
            / ((n_periods - 1) as f64)
    } else {
        0.0
    };
    let std_r = libm::sqrt(var_r);
    let annualized_sharpe = if std_r > 1e-15 {
        (mean_r / std_r) * libm::sqrt(spec.periods_per_year)
    } else {
        0.0
    };

    Ok(MultiAssetBacktestResult {
        equity_curve,
        net_returns,
        gross_returns,
        total_cost_cash,
        mean_turnover: total_turnover / n_f,
        annualized_sharpe,
        max_drawdown_pct: max_dd,
    })
}

/// Payload categories scheduled inside [`EventSimulator`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum SimEventPayload {
    /// Market-data packet arriving at the strategy wire boundary.
    MarketFeedArrival {
        /// Feed packet index in the replay buffer.
        packet_index: u64,
    },
    /// Strategy order or cancel packet reaching the exchange matching engine.
    VenueOrderArrival {
        /// Internal command index.
        command_index: u64,
    },
    /// Exchange ack, fill, or `CancelReject` arriving back at the strategy OMS.
    StrategyAckArrival {
        /// Internal ack index.
        ack_index: u64,
    },
    /// Scheduled periodic or one-shot strategy timer wakeup.
    TimerWakeup {
        /// Caller-assigned timer tag.
        timer_id: u32,
    },
}

/// Total-ordered discrete simulation event with tie-breaking monotonic `sequence`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SimEvent {
    /// Delivery timestamp in nanoseconds.
    pub timestamp_ns: UnixNanos,
    /// Strictly increasing insertion counter guaranteeing deterministic tie-breaking across platforms.
    pub sequence: u64,
    /// Scheduled event payload.
    pub payload: SimEventPayload,
}

impl Ord for SimEvent {
    fn cmp(&self, other: &Self) -> core::cmp::Ordering {
        self.timestamp_ns
            .cmp(&other.timestamp_ns)
            .then_with(|| self.sequence.cmp(&other.sequence))
    }
}

impl PartialOrd for SimEvent {
    fn partial_cmp(&self, other: &Self) -> Option<core::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// Deterministic nanosecond discrete-event scheduler.
#[derive(Debug, Default)]
pub struct EventSimulator {
    clock: SimClock,
    heap: BinaryHeap<Reverse<SimEvent>>,
    next_seq: u64,
}

impl EventSimulator {
    /// Creates an empty [`EventSimulator`] anchored at `start_ns`.
    #[must_use]
    pub fn new(start_ns: UnixNanos) -> Self {
        Self {
            clock: SimClock::new(start_ns),
            heap: BinaryHeap::new(),
            next_seq: 0,
        }
    }

    /// Returns the current simulation timestamp.
    #[must_use]
    pub fn now_ns(&self) -> UnixNanos {
        self.clock.now_ns()
    }

    /// Schedules `payload` at `timestamp_ns` (clamped monotonically to `>= now_ns()`).
    pub fn schedule(&mut self, timestamp_ns: UnixNanos, payload: SimEventPayload) {
        let effective_ts = timestamp_ns.max(self.clock.now_ns());
        let seq = self.next_seq;
        self.next_seq = self.next_seq.saturating_add(1);
        self.heap.push(Reverse(SimEvent {
            timestamp_ns: effective_ts,
            sequence: seq,
            payload,
        }));
    }

    /// Pops the earliest scheduled [`SimEvent`] and advances the internal [`SimClock`].
    pub fn pop_next(&mut self) -> Option<SimEvent> {
        let Reverse(ev) = self.heap.pop()?;
        self.clock.advance_to(ev.timestamp_ns);
        Some(ev)
    }
}

fn eval_single_series(cfg: &VectorBacktestConfig, weights: &[f64], asset_returns: &[f64]) -> f64 {
    let cost_rate = cfg.linear_cost_bps.as_fraction();
    let mut equity = cfg.initial_equity;
    let mut prev_w = 0.0_f64;
    for (&w, &r) in weights.iter().zip(asset_returns.iter()) {
        let turnover = (w - prev_w).abs();
        let net_ret =
            w * r - turnover * cost_rate - cfg.sqrt_impact_coeff * libm::sqrt(turnover) * 1e-4;
        equity *= 1.0 + net_ret;
        prev_w = w;
    }
    equity
}

/// Evaluates a batch of weight trajectories against `asset_returns` deterministically in input
/// order, utilizing `Rayon` multi-core parallelism when the `parallel` feature is active.
#[must_use]
pub fn evaluate_vector_sweep(
    cfg: &VectorBacktestConfig,
    weight_candidates: &[Vec<f64>],
    asset_returns: &[f64],
) -> Vec<f64> {
    #[cfg(feature = "parallel")]
    {
        use rayon::prelude::*;
        weight_candidates
            .par_iter()
            .map(|w| eval_single_series(cfg, w, asset_returns))
            .collect()
    }
    #[cfg(not(feature = "parallel"))]
    {
        weight_candidates
            .iter()
            .map(|w| eval_single_series(cfg, w, asset_returns))
            .collect()
    }
}
