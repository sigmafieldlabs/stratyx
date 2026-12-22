//! Pre-trade impact, Perold (1988) Implementation Shortfall, $O(1)$ streaming multi-horizon
//! markout wheels, venue scorecards, and A/B routing statistical power (`AN01`).

use std::collections::{BTreeMap, VecDeque};

use serde::{Deserialize, Serialize};
use stratyx_core::{Error, Result, Side, UnixNanos};
use stratyx_data::FillRecordRow;

/// Pre-trade market-impact, spread cost, and timing-risk estimate for a parent order (`AN01`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PreTradeImpactEstimate {
    /// Expected square-root permanent + temporary market impact in basis points.
    pub expected_impact_bps: f64,
    /// Expected half-spread + explicit fee cost in basis points.
    pub spread_and_fee_bps: f64,
    /// Total expected execution cost (`expected_impact_bps + spread_and_fee_bps`).
    pub total_expected_cost_bps: f64,
    /// Execution price-drift standard deviation (`1-sigma` timing risk) over horizon in bps.
    pub timing_risk_std_bps: f64,
}

/// Estimates pre-trade cost and timing risk under the institutional Square-Root Law
/// $\mathbb{E}[\text{Impact}] = Y \sigma_{\text{daily}} \sqrt{Q / V_{\text{ADV}}}$.
///
/// # Errors
///
/// Returns [`Error::Validation`] if `order_notional <= 0`, `adv_notional <= 0`, or `daily_vol <= 0`.
pub fn estimate_pre_trade_impact(
    order_notional: f64,
    adv_notional: f64,
    daily_vol: f64,
    y_coeff: f64,
    spread_and_fee_bps: f64,
    horizon_fraction_of_day: f64,
) -> Result<PreTradeImpactEstimate> {
    if !(order_notional > 0.0
        && adv_notional > 0.0
        && daily_vol > 0.0
        && y_coeff >= 0.0
        && horizon_fraction_of_day >= 0.0)
    {
        return Err(Error::invalid(
            "tca.pre_trade",
            "requires positive order_notional, adv_notional, daily_vol, and non-negative y_coeff/horizon",
        ));
    }
    let impact_bps = y_coeff * daily_vol * libm::sqrt(order_notional / adv_notional) * 10_000.0;
    // Variance of arithmetic average execution price over uniform TWAP horizon T is (1/3) sigma^2 T!
    let timing_std_bps = daily_vol * libm::sqrt(horizon_fraction_of_day / 3.0) * 10_000.0;
    Ok(PreTradeImpactEstimate {
        expected_impact_bps: impact_bps,
        spread_and_fee_bps,
        total_expected_cost_bps: impact_bps + spread_and_fee_bps,
        timing_risk_std_bps: timing_std_bps,
    })
}

/// Strongly-typed inputs for Perold (1988) 4-component Implementation Shortfall evaluation.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ImplementationShortfallInput {
    /// Order direction (`Buy` or `Sell`).
    pub side: Side,
    /// Total intended parent-order quantity (`> 0`).
    pub target_qty: f64,
    /// Cumulative executed child-order quantity (`0 <= executed_qty <= target_qty`).
    pub executed_qty: f64,
    /// Portfolio manager decision benchmark price (`> 0`).
    pub decision_price: f64,
    /// Market mid-price upon release to execution desk/algo (`> 0`).
    pub arrival_price: f64,
    /// Volume-weighted average execution price across fills.
    pub avg_fill_price: f64,
    /// Horizon close price used to value unexecuted residual quantity (`> 0`).
    pub horizon_close_price: f64,
    /// Explicit commissions + exchange fees net of rebates in quote currency.
    pub explicit_fees_cash: f64,
}

/// Exact telescoping Perold (1988) Implementation Shortfall breakdown in quote currency and bps.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ImplementationShortfallBreakdown {
    /// Slippage incurred between decision price $P_d$ and desk/algo arrival price $P_0$ on filled qty.
    pub delay_cost_cash: f64,
    /// Market impact and spread cost between arrival price $P_0$ and average fill price $\bar{P}_{\text{exec}}$.
    pub execution_impact_cash: f64,
    /// Unfilled residual opportunity cost $(Q - Q_{\text{exec}})(P_{\text{end}} - P_d)$ (signed by side).
    pub opportunity_cost_cash: f64,
    /// Explicit brokerage commissions + exchange fees minus maker/inverted rebates.
    pub explicit_fees_cash: f64,
    /// Total Implementation Shortfall (`delay + execution_impact + opportunity + explicit_fees`).
    pub total_shortfall_cash: f64,
    /// Total Implementation Shortfall normalized by decision notional $Q \cdot P_d$ in basis points.
    pub total_shortfall_bps: f64,
}

impl ImplementationShortfallBreakdown {
    /// Computes the exact Perold Implementation Shortfall decomposition from `input`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `target_qty <= 0`, `executed_qty < 0`,
    /// `executed_qty > target_qty`, or benchmark prices are non-positive.
    pub fn compute(input: &ImplementationShortfallInput) -> Result<Self> {
        if !(input.target_qty > 0.0
            && input.executed_qty >= 0.0
            && input.executed_qty <= input.target_qty)
        {
            return Err(Error::invalid(
                "tca.quantities",
                "requires 0 <= executed_qty <= target_qty and target_qty > 0",
            ));
        }
        if !(input.decision_price > 0.0
            && input.arrival_price > 0.0
            && input.horizon_close_price > 0.0)
        {
            return Err(Error::invalid("tca.prices", "benchmark prices must be > 0"));
        }

        let s = input.side.sign() as f64;
        let unfilled_qty = input.target_qty - input.executed_qty;
        let delay_cost_cash = s * input.executed_qty * (input.arrival_price - input.decision_price);
        let execution_impact_cash = if input.executed_qty > 0.0 {
            s * input.executed_qty * (input.avg_fill_price - input.arrival_price)
        } else {
            0.0
        };
        let opportunity_cost_cash =
            s * unfilled_qty * (input.horizon_close_price - input.decision_price);
        let total_shortfall_cash = delay_cost_cash
            + execution_impact_cash
            + opportunity_cost_cash
            + input.explicit_fees_cash;
        let decision_notional = input.target_qty * input.decision_price;
        let total_shortfall_bps = (total_shortfall_cash / decision_notional) * 10_000.0;

        Ok(Self {
            delay_cost_cash,
            execution_impact_cash,
            opportunity_cost_cash,
            explicit_fees_cash: input.explicit_fees_cash,
            total_shortfall_cash,
            total_shortfall_bps,
        })
    }
}

/// Single horizon sample on a post-trade adverse-selection markout curve.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct MarkoutPoint {
    /// Post-fill evaluation horizon in nanoseconds (e.g. `+1_000_000` for `+1ms`).
    pub horizon_ns: u64,
    /// Mean signed mid-price markout PnL per unit quantity in bps (`< 0` denotes toxic fill).
    pub mean_markout_bps: f64,
}

/// Multi-horizon post-trade markout summary decomposing gross spread capture vs. toxicity.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct MarkoutProfile {
    /// Instantaneous half-spread captured at fill (`(mid_at_fill - fill_price) * side_sign`) in bps.
    pub instantaneous_edge_bps: f64,
    /// Net exchange rebate (`> 0`) or fee (`< 0`) in bps.
    pub net_rebate_bps: f64,
    /// Ordered post-fill horizon curve (`+100µs` .. `+5m`).
    pub curve: Vec<MarkoutPoint>,
}

#[derive(Debug, Clone, Copy)]
struct PendingMarkoutFill {
    due_ns: UnixNanos,
    side: Side,
    qty: f64,
    fill_price: f64,
}

/// $O(1)$ amortized streaming multi-horizon post-trade markout wheel (`AN01`).
///
/// Maintains one FIFO `VecDeque` per configured horizon (`+1ms`, `+10ms`, `+100ms`, `+1s`, `+10s`)
/// so every arriving mid-price tick resolves matured markouts strictly in chronological order
/// without scanning historical fills.
#[derive(Debug, Clone)]
pub struct StreamingMarkoutWheel {
    horizons_ns: Vec<u64>,
    queues: Vec<VecDeque<PendingMarkoutFill>>,
    weighted_bps_sums: Vec<f64>,
    resolved_weights: Vec<f64>,
    edge_bps_sum: f64,
    rebate_bps_sum: f64,
    total_fill_weight: f64,
}

impl StreamingMarkoutWheel {
    /// Creates a [`StreamingMarkoutWheel`] for strictly positive `horizons_ns`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `horizons_ns` is empty or contains `0`.
    pub fn new(mut horizons_ns: Vec<u64>) -> Result<Self> {
        if horizons_ns.is_empty() || horizons_ns.contains(&0) {
            return Err(Error::invalid(
                "markout_wheel.horizons",
                "requires at least one positive horizon in nanoseconds",
            ));
        }
        horizons_ns.sort_unstable();
        horizons_ns.dedup();
        let k = horizons_ns.len();
        Ok(Self {
            horizons_ns,
            queues: vec![VecDeque::new(); k],
            weighted_bps_sums: vec![0.0; k],
            resolved_weights: vec![0.0; k],
            edge_bps_sum: 0.0,
            rebate_bps_sum: 0.0,
            total_fill_weight: 0.0,
        })
    }

    /// Registers an executed fill at `fill_ns` with simultaneous `mid_at_fill` and `fee_cash`
    /// (`fee_cash < 0` denotes a maker/inverted rebate).
    pub fn record_fill(
        &mut self,
        fill_ns: UnixNanos,
        side: Side,
        qty: f64,
        fill_price: f64,
        mid_at_fill: f64,
        fee_cash: f64,
    ) {
        if qty <= 0.0 || fill_price <= 0.0 || mid_at_fill <= 0.0 {
            return;
        }
        let s = side.sign() as f64;
        let edge_bps = s * ((mid_at_fill - fill_price) / mid_at_fill) * 10_000.0;
        let notional = qty * fill_price;
        let rebate_bps = (-fee_cash / notional) * 10_000.0;
        self.edge_bps_sum += qty * edge_bps;
        self.rebate_bps_sum += qty * rebate_bps;
        self.total_fill_weight += qty;

        for (h_idx, &h_ns) in self.horizons_ns.iter().enumerate() {
            self.queues[h_idx].push_back(PendingMarkoutFill {
                due_ns: fill_ns.saturating_add_ns(h_ns),
                side,
                qty,
                fill_price,
            });
        }
    }

    /// Advances the wheel to `(ts_ns, current_mid)`, resolving all fills whose horizon has matured.
    pub fn on_mid_tick(&mut self, ts_ns: UnixNanos, current_mid: f64) {
        if current_mid <= 0.0 {
            return;
        }
        for h_idx in 0..self.horizons_ns.len() {
            while let Some(&front) = self.queues[h_idx].front() {
                if front.due_ns > ts_ns {
                    break;
                }
                let _ = self.queues[h_idx].pop_front();
                let s = front.side.sign() as f64;
                let markout_bps =
                    s * ((current_mid - front.fill_price) / front.fill_price) * 10_000.0;
                self.weighted_bps_sums[h_idx] += front.qty * markout_bps;
                self.resolved_weights[h_idx] += front.qty;
            }
        }
    }

    /// Snapshots the volume-weighted [`MarkoutProfile`] across all resolved fills.
    #[must_use]
    pub fn summary(&self) -> MarkoutProfile {
        let denom = self.total_fill_weight.max(1e-12);
        let curve = self
            .horizons_ns
            .iter()
            .enumerate()
            .map(|(idx, &h)| {
                let w = self.resolved_weights[idx];
                MarkoutPoint {
                    horizon_ns: h,
                    mean_markout_bps: if w > 0.0 {
                        self.weighted_bps_sums[idx] / w
                    } else {
                        0.0
                    },
                }
            })
            .collect();
        MarkoutProfile {
            instantaneous_edge_bps: if self.total_fill_weight > 0.0 {
                self.edge_bps_sum / denom
            } else {
                0.0
            },
            net_rebate_bps: if self.total_fill_weight > 0.0 {
                self.rebate_bps_sum / denom
            } else {
                0.0
            },
            curve,
        }
    }
}

/// Aggregated execution-quality scorecard for a single venue (`MiFID II RTS 27/28` / Best-Ex audit).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct VenueScorecard {
    /// Venue slug (`"NASDAQ"`, `"EDGX_INV"`, `"IEX_DARK"`).
    pub venue: String,
    /// Number of fills executed on this venue.
    pub fill_count: u64,
    /// Executed share/lot quantity.
    pub total_qty: f64,
    /// Fraction of overall blotter volume executed on this venue (`[0.0, 1.0]`).
    pub volume_share: f64,
    /// Volume-weighted instantaneous spread capture (`> 0`) or spread paid (`< 0`) vs mid at fill (`bps`).
    pub spread_capture_bps: f64,
    /// Volume-weighted `+1s` adverse-selection mid movement after fill (`< 0` = toxic movement against us, `bps`).
    pub adverse_selection_1s_bps: f64,
    /// Net exchange rebate (`> 0`) or fee (`< 0`) in basis points.
    pub net_rebate_bps: f64,
    /// Net all-in `+1s` markout PnL (`spread_capture + adverse_selection_1s + net_rebate`, `bps`).
    pub net_markout_1s_bps: f64,
}

/// Computes sorted [`VenueScorecard`]s across a post-trade [`FillRecordRow`] blotter.
#[must_use]
pub fn compute_venue_scorecards(fills: &[FillRecordRow]) -> Vec<VenueScorecard> {
    if fills.is_empty() {
        return Vec::new();
    }
    let grand_qty: f64 = fills.iter().map(|f| f.qty).sum::<f64>().max(1e-12);
    let mut by_venue: BTreeMap<String, Vec<&FillRecordRow>> = BTreeMap::new();
    for f in fills {
        by_venue.entry(f.venue.clone()).or_default().push(f);
    }

    let mut cards = Vec::with_capacity(by_venue.len());
    for (venue, rows) in by_venue {
        let mut v_qty = 0.0_f64;
        let mut spread_num = 0.0_f64;
        let mut adv_num = 0.0_f64;
        let mut reb_num = 0.0_f64;

        for r in &rows {
            let s = r.side.sign() as f64;
            let sp_bps = s * ((r.mid_at_fill - r.fill_price) / r.mid_at_fill) * 10_000.0;
            let adv_bps = s * ((r.mid_plus_1s - r.mid_at_fill) / r.mid_at_fill) * 10_000.0;
            let reb_bps = (-r.fee_cash / (r.qty * r.fill_price)) * 10_000.0;
            v_qty += r.qty;
            spread_num += r.qty * sp_bps;
            adv_num += r.qty * adv_bps;
            reb_num += r.qty * reb_bps;
        }

        let denom = v_qty.max(1e-12);
        let sc = spread_num / denom;
        let adv = adv_num / denom;
        let reb = reb_num / denom;
        cards.push(VenueScorecard {
            venue,
            fill_count: rows.len() as u64,
            total_qty: v_qty,
            volume_share: v_qty / grand_qty,
            spread_capture_bps: sc,
            adverse_selection_1s_bps: adv,
            net_rebate_bps: reb,
            net_markout_1s_bps: sc + adv + reb,
        });
    }

    cards.sort_by(|a, b| b.net_markout_1s_bps.total_cmp(&a.net_markout_1s_bps));
    cards
}

/// Computes minimum required parent orders *per arm* in a two-arm randomized A/B algo-wheel
/// routing experiment to detect a mean shortfall difference of `min_detectable_diff_bps > 0`
/// given order-level IS noise `shortfall_std_bps > 0` at 2-sided `alpha = 0.05` and `power = 0.80`
/// (or caller-supplied `z_alpha_half`, `z_power`).
///
/// For standard 95% confidence / 80% power (`z_alpha_half = 1.96`, `z_power = 0.8416`),
/// $N_{\text{arm}} = \lceil 2 \cdot (2.8016 \cdot \sigma / \Delta)^2 \rceil$.
#[must_use]
pub fn ab_routing_min_sample_size(
    shortfall_std_bps: f64,
    min_detectable_diff_bps: f64,
    z_alpha_half: f64,
    z_power: f64,
) -> u64 {
    if shortfall_std_bps <= 0.0
        || min_detectable_diff_bps <= 0.0
        || z_alpha_half <= 0.0
        || z_power <= 0.0
    {
        return 0;
    }
    let ratio = ((z_alpha_half + z_power) * shortfall_std_bps) / min_detectable_diff_bps;
    libm::ceil(2.0 * ratio * ratio) as u64
}
