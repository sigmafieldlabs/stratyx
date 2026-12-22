//! Strategic parent-order execution schedules:
//! - Closed-form & alpha-tilted Almgren–Chriss (2000) / Cartea–Jaimungal (2015);
//! - Obizhaeva–Wang (2013) transient-resilience schedules;
//! - Uniform `TWAP` & intraday U-shape seasonality `VWAP`;
//! - Stateful `BoundedPovController` and `MultiLegSpreadExecutor` (`EX01`).

use serde::{Deserialize, Serialize};
use stratyx_core::{Error, LotQty, PriceTicks, Result, Side};

/// Uniform linear `TWAP` remaining-inventory schedule $[X_0, \dots, 0]$ across `steps` slices.
///
/// # Errors
///
/// Returns [`Error::Validation`] if `initial_qty <= 0` or `steps == 0`.
pub fn twap_inventory_schedule(initial_qty: f64, steps: usize) -> Result<Vec<f64>> {
    if !(initial_qty > 0.0 && initial_qty.is_finite()) || steps == 0 {
        return Err(Error::invalid(
            "twap.inputs",
            "requires initial_qty > 0 and steps >= 1",
        ));
    }
    let mut path = Vec::with_capacity(steps + 1);
    for j in 0..=steps {
        let rem = initial_qty * (1.0 - (j as f64) / (steps as f64));
        path.push(rem.max(0.0));
    }
    Ok(path)
}

/// Generates an institutional U-shaped intraday volume seasonality profile of length `steps`
/// summing identically to `1.0`, parameterized by `bowl_curvature >= 0.0` (`1.2` typical US equities).
///
/// # Errors
///
/// Returns [`Error::Validation`] if `steps == 0` or `bowl_curvature < 0`.
pub fn equity_u_shape_volume_profile(steps: usize, bowl_curvature: f64) -> Result<Vec<f64>> {
    if steps == 0 || !(bowl_curvature >= 0.0 && bowl_curvature.is_finite()) {
        return Err(Error::invalid(
            "vwap.profile",
            "requires steps >= 1 and bowl_curvature >= 0",
        ));
    }
    let mut weights = Vec::with_capacity(steps);
    let mut sum = 0.0_f64;
    for j in 0..steps {
        let u = ((j as f64) + 0.5) / (steps as f64);
        let centered = 2.0 * u - 1.0;
        let w = 1.0 + bowl_curvature * centered * centered;
        weights.push(w);
        sum += w;
    }
    for w in &mut weights {
        *w /= sum;
    }
    Ok(weights)
}

/// Computes remaining-inventory schedule $[x_0, x_1, \dots, x_N]$ following `volume_weights`.
///
/// # Errors
///
/// Returns [`Error::Validation`] if `initial_qty <= 0`, `volume_weights` is empty, or any weight `< 0`.
pub fn vwap_inventory_schedule(initial_qty: f64, volume_weights: &[f64]) -> Result<Vec<f64>> {
    if !(initial_qty > 0.0 && initial_qty.is_finite()) || volume_weights.is_empty() {
        return Err(Error::invalid(
            "vwap.inputs",
            "requires initial_qty > 0 and non-empty volume_weights",
        ));
    }
    let total_w: f64 = volume_weights.iter().copied().sum();
    if volume_weights.iter().any(|&w| w < 0.0 || !w.is_finite()) || total_w <= 1e-15 {
        return Err(Error::invalid(
            "vwap.volume_weights",
            "weights must be non-negative with positive sum",
        ));
    }
    let mut path = Vec::with_capacity(volume_weights.len() + 1);
    let mut cum = 0.0_f64;
    path.push(initial_qty);
    for (idx, &w) in volume_weights.iter().enumerate() {
        cum += w / total_w;
        if idx + 1 == volume_weights.len() {
            path.push(0.0);
        } else {
            path.push((initial_qty * (1.0 - cum)).max(0.0));
        }
    }
    Ok(path)
}

/// Computes the remaining inventory trajectory $[x_0, x_1, \dots, x_N]$ across `steps` equal slices
/// over horizon `horizon_sec` under Almgren–Chriss (2000) mean-variance execution:
///
/// $$x_j = X_0 \frac{\sinh(\kappa (T - t_j))}{\sinh(\kappa T)}, \qquad \kappa = \sqrt{\frac{\lambda \sigma^2}{\eta}}.$$
///
/// # Errors
///
/// Returns [`Error::Validation`] if `initial_qty <= 0`, `steps == 0`, `horizon_sec <= 0`,
/// `volatility < 0`, `temp_impact_eta <= 0`, or `risk_aversion < 0`.
pub fn almgren_chriss_inventory_schedule(
    initial_qty: f64,
    horizon_sec: f64,
    steps: usize,
    volatility: f64,
    temp_impact_eta: f64,
    risk_aversion: f64,
) -> Result<Vec<f64>> {
    if !(initial_qty > 0.0 && initial_qty.is_finite()) {
        return Err(Error::invalid("ac.initial_qty", "must be finite and > 0"));
    }
    if steps == 0 {
        return Err(Error::invalid("ac.steps", "steps must be >= 1"));
    }
    if !(horizon_sec > 0.0 && horizon_sec.is_finite()) {
        return Err(Error::invalid("ac.horizon_sec", "must be finite and > 0"));
    }
    if !(volatility >= 0.0 && temp_impact_eta > 0.0 && risk_aversion >= 0.0) {
        return Err(Error::invalid(
            "ac.parameters",
            "requires volatility >= 0, temp_impact_eta > 0, risk_aversion >= 0",
        ));
    }

    let kappa = libm::sqrt((risk_aversion * volatility * volatility) / temp_impact_eta);
    let kt = kappa * horizon_sec;
    let mut path = Vec::with_capacity(steps + 1);
    let dt = horizon_sec / (steps as f64);

    if kt < 1e-6 {
        return twap_inventory_schedule(initial_qty, steps);
    }

    // Overflow-proof form of sinh(kappa * (T - t_j)) / sinh(kappa * T) for arbitrarily large kappa * T:
    // sinh(kappa * (T - t_j)) / sinh(kappa * T) == exp(-kappa * t_j) * (1 - exp(-2 * kappa * (T - t_j))) / (1 - exp(-2 * kappa * T))
    let denom = 1.0 - libm::exp(-2.0 * kt);
    for j in 0..steps {
        let t_j = (j as f64) * dt;
        let t_rem = (horizon_sec - t_j).max(0.0);
        let numer = libm::exp(-kappa * t_j) * (1.0 - libm::exp(-2.0 * kappa * t_rem));
        path.push(initial_qty * (numer / denom));
    }
    path.push(0.0);
    Ok(path)
}

/// Alpha-tilted Almgren–Chriss schedule incorporating signed favorable drift `favorable_alpha_per_sec`
/// (`> 0` means price is drifting *against* our side—e.g. rising while we buy—requiring faster
/// front-loading; `< 0` means favorable price drift allowing patient back-loading), clamped
/// monotonically inside `[0, initial_qty]`.
///
/// # Errors
///
/// Propagates [`almgren_chriss_inventory_schedule`] validation errors.
pub fn almgren_chriss_alpha_tilted_schedule(
    initial_qty: f64,
    horizon_sec: f64,
    steps: usize,
    volatility: f64,
    temp_impact_eta: f64,
    risk_aversion: f64,
    adverse_drift_per_sec: f64,
) -> Result<Vec<f64>> {
    let base = almgren_chriss_inventory_schedule(
        initial_qty,
        horizon_sec,
        steps,
        volatility,
        temp_impact_eta,
        risk_aversion,
    )?;
    if adverse_drift_per_sec.abs() <= 1e-15 {
        return Ok(base);
    }
    // Perturbation from Euler-Lagrange ODE:eta * x'' - lambda * sigma^2 * x = -adverse_drift / 2
    // => quadratic bridge - (adverse_drift / (4 * eta)) * t * (T - t) subtracted from remaining inventory!
    let dt = horizon_sec / (steps as f64);
    let mut tilted = Vec::with_capacity(steps + 1);
    tilted.push(initial_qty);
    let mut prev = initial_qty;
    for (j, &b_val) in base.iter().enumerate().take(steps).skip(1) {
        let t = (j as f64) * dt;
        let bridge = (adverse_drift_per_sec / (4.0 * temp_impact_eta)) * t * (horizon_sec - t);
        let raw = (b_val - bridge).clamp(0.0, prev);
        tilted.push(raw);
        prev = raw;
    }
    tilted.push(0.0);
    Ok(tilted)
}

/// Closed-form Obizhaeva–Wang (2013) transient-impact schedule with order-book resilience $\rho$.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ObizhaevaWangSchedule {
    /// Initial discrete block impulse at $t = 0$.
    pub initial_impulse: f64,
    /// Constant continuous interior trading rate over $t \in (0, T)$.
    pub continuous_rate_per_sec: f64,
    /// Terminal discrete block impulse at $t = T$.
    pub terminal_impulse: f64,
}

/// Solves the optimal risk-neutral Obizhaeva–Wang (2013) execution schedule for `total_qty` over
/// `horizon_sec` with exponential order-book resilience `resilience_rho` ($\rho > 0$):
///
/// $$\Delta X_0 = \Delta X_T = \frac{X_0}{2 + \rho T}, \qquad \dot{x}_t = \frac{\rho X_0}{2 + \rho T}.$$
///
/// # Errors
///
/// Returns [`Error::Validation`] if inputs are non-positive.
pub fn obizhaeva_wang_schedule(
    total_qty: f64,
    horizon_sec: f64,
    resilience_rho: f64,
) -> Result<ObizhaevaWangSchedule> {
    if !(total_qty > 0.0 && horizon_sec > 0.0 && resilience_rho > 0.0) {
        return Err(Error::invalid(
            "ow.parameters",
            "total_qty, horizon_sec, and resilience_rho must all be > 0",
        ));
    }
    let denom = 2.0 + resilience_rho * horizon_sec;
    let impulse = total_qty / denom;
    let rate = (resilience_rho * total_qty) / denom;
    Ok(ObizhaevaWangSchedule {
        initial_impulse: impulse,
        continuous_rate_per_sec: rate,
        terminal_impulse: impulse,
    })
}

/// Discretizes [`obizhaeva_wang_schedule`] into an $(N + 1)$-point remaining-inventory trajectory
/// $[X_0, x_1, \dots, x_{N-1}, 0]$ allocating the opening block into slice 1 and the closing block
/// into slice $N$.
///
/// # Errors
///
/// Propagates [`obizhaeva_wang_schedule`] errors or `steps == 0`.
pub fn obizhaeva_wang_inventory_schedule(
    total_qty: f64,
    horizon_sec: f64,
    steps: usize,
    resilience_rho: f64,
) -> Result<Vec<f64>> {
    if steps == 0 {
        return Err(Error::invalid("ow.steps", "steps must be >= 1"));
    }
    if steps == 1 {
        return Ok(vec![total_qty, 0.0]);
    }
    let ow = obizhaeva_wang_schedule(total_qty, horizon_sec, resilience_rho)?;
    let dt = horizon_sec / (steps as f64);
    let mut path = Vec::with_capacity(steps + 1);
    path.push(total_qty);
    let mut rem = total_qty - ow.initial_impulse;
    for j in 1..steps {
        rem = (rem - ow.continuous_rate_per_sec * dt).max(ow.terminal_impulse);
        let _ = j;
        path.push(rem);
    }
    path.push(0.0);
    Ok(path)
}

/// Bounded Participation-of-Volume (`POV`) execution controller configuration.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct BoundedPovConfig {
    /// Target fraction of observed market volume (`0 < min_rate <= target_rate <= max_rate < 1`).
    pub target_rate: f64,
    /// Minimum participation floor preserving schedule progress during volume droughts.
    pub min_rate: f64,
    /// Maximum participation ceiling bounding footprint during liquidity vacuums.
    pub max_rate: f64,
}

/// Stateful Participation-of-Volume (`POV`) parent-order slicer.
#[derive(Debug, Clone, Copy)]
pub struct BoundedPovController {
    cfg: BoundedPovConfig,
    remaining_qty: i64,
}

impl BoundedPovController {
    /// Validates `cfg` and initializes a [`BoundedPovController`] for `target_qty`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if rates do not satisfy `0.0 <= min <= target <= max < 1.0`.
    pub fn new(cfg: BoundedPovConfig, target_qty: LotQty) -> Result<Self> {
        if !(target_qty.0 > 0
            && cfg.min_rate >= 0.0
            && cfg.target_rate >= cfg.min_rate
            && cfg.max_rate >= cfg.target_rate
            && cfg.max_rate < 1.0)
        {
            return Err(Error::invalid(
                "pov.config",
                "requires target_qty > 0 and 0 <= min_rate <= target_rate <= max_rate < 1",
            ));
        }
        Ok(Self {
            cfg,
            remaining_qty: target_qty.0,
        })
    }

    /// Remaining parent lots still to execute.
    #[must_use]
    pub const fn remaining_qty(&self) -> LotQty {
        LotQty(self.remaining_qty)
    }

    /// Computes child slice quantity upon observing `market_volume` print, adjusting urgency by
    /// `schedule_lag_ratio` (`1.0` = on schedule, `> 1.0` = behind schedule).
    pub fn next_slice(&mut self, market_volume: LotQty, schedule_lag_ratio: f64) -> LotQty {
        if self.remaining_qty <= 0 || market_volume.0 <= 0 {
            return LotQty::ZERO;
        }
        let eff_rate = (self.cfg.target_rate * schedule_lag_ratio.max(0.5))
            .clamp(self.cfg.min_rate, self.cfg.max_rate);
        let desired = libm::ceil((market_volume.0 as f64) * eff_rate) as i64;
        let slice = desired.clamp(0, self.remaining_qty);
        self.remaining_qty -= slice;
        LotQty(slice)
    }
}

/// Constituent leg quote for [`MultiLegSpreadExecutor`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SpreadLegQuote {
    /// Direction of leg when buying `1` unit of the spread (`Buy` = `+ratio`, `Sell` = `-ratio`).
    pub side: Side,
    /// Integer leg ratio (`>= 1`).
    pub ratio: u16,
    /// Current executable bid price in ticks.
    pub bid_ticks: PriceTicks,
    /// Current executable ask price in ticks.
    pub ask_ticks: PriceTicks,
}

/// Multi-leg spread / option-combo legging controller computing implied passive anchor quotes and
/// legging-risk bailout triggers (`EX01`).
#[derive(Debug, Clone, Copy)]
pub struct MultiLegSpreadExecutor {
    target_spread_ticks: f64,
    max_legging_slippage_ticks: f64,
}

impl MultiLegSpreadExecutor {
    /// Creates a spread executor targeting net package price `<= target_spread_ticks` with emergency
    /// bailout threshold `max_legging_slippage_ticks >= 0.0`.
    #[must_use]
    pub const fn new(target_spread_ticks: f64, max_legging_slippage_ticks: f64) -> Self {
        Self {
            target_spread_ticks,
            max_legging_slippage_ticks,
        }
    }

    /// Evaluates total aggressive crossing cost of buying `1` spread unit across all `legs`.
    #[must_use]
    pub fn instantaneous_package_cost(&self, legs: &[SpreadLegQuote]) -> f64 {
        let mut net = 0.0_f64;
        for l in legs {
            let r = f64::from(l.ratio);
            match l.side {
                Side::Buy => net += r * (l.ask_ticks.0 as f64),
                Side::Sell => net -= r * (l.bid_ticks.0 as f64),
            }
        }
        net
    }

    /// Computes the passive bid price to rest on `legs[0]` (assumed `Side::Buy`, `ratio == 1`) so
    /// immediately hedging `legs[1..]` at their executable touch achieves `<= target_spread_ticks`.
    #[must_use]
    pub fn implied_anchor_bid(&self, hedge_legs: &[SpreadLegQuote]) -> PriceTicks {
        let hedge_cost = self.instantaneous_package_cost(hedge_legs);
        PriceTicks(libm::floor(self.target_spread_ticks - hedge_cost) as i64)
    }

    /// Returns `true` if `hedge_legs` moved adversely past `anchor_fill_price + hedge_cost > target + max_legging_slippage`,
    /// requiring an immediate market bailout hedge.
    #[must_use]
    pub fn requires_bailout_sweep(
        &self,
        anchor_fill_price: PriceTicks,
        hedge_legs: &[SpreadLegQuote],
    ) -> bool {
        let total = (anchor_fill_price.0 as f64) + self.instantaneous_package_cost(hedge_legs);
        total > self.target_spread_ticks + self.max_legging_slippage_ticks
    }
}
