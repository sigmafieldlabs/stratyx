//! Automated Market Maker (`AMM`) microstructure curves (`BK04`):
//! - Constant-product $x \cdot y = k$ pools (`Uniswap v2`) with exact fee-adjusted swaps & impact;
//! - Concentrated-liquidity discrete-tick pools (`Uniswap v3/v4`) with multi-tick boundary
//!   traversal, LP option-equivalent Greeks ($\Delta_{\text{LP}}, \Gamma_{\text{LP}}$), and
//!   analytical + pathwise realized Loss-Versus-Rebalancing (`LVR`, Milionis et al. 2022).

use serde::{Deserialize, Serialize};
use stratyx_core::{Bps, Error, Result};

const TICK_BASE: f64 = 1.0001;

/// Converts a discrete `Uniswap v3/v4` integer `tick` into spot price $P = 1.0001^{\text{tick}}$.
#[must_use]
pub fn tick_to_price(tick: i32) -> f64 {
    libm::pow(TICK_BASE, f64::from(tick))
}

/// Converts a discrete `Uniswap v3/v4` integer `tick` into $\sqrt{P} = 1.0001^{\text{tick}/2}$.
#[must_use]
pub fn tick_to_sqrt_price(tick: i32) -> f64 {
    libm::pow(TICK_BASE, 0.5 * f64::from(tick))
}

/// Converts a strictly positive spot `price` into its floor `Uniswap v3/v4` integer tick index.
#[must_use]
pub fn price_to_tick(price: f64) -> i32 {
    let ln_base = libm::log(TICK_BASE);
    libm::floor(libm::log(price.max(1e-18)) / ln_base) as i32
}

/// Swap execution summary emitted by [`ConstantProductPool`] and [`ConcentratedAmmPool`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct AmmSwapOutcome {
    /// Gross input token amount supplied by trader.
    pub amount_in: f64,
    /// Net output token amount received by trader.
    pub amount_out: f64,
    /// Total LP fee retained in input-token units.
    pub fee_paid_in: f64,
    /// Post-swap marginal pool spot price (`token1 / token0`).
    pub post_spot_price: f64,
    /// Execution slippage relative to pre-swap marginal spot price in basis points.
    pub price_impact_bps: f64,
    /// Number of initialized concentrated-liquidity tick boundaries crossed (`0` on v2).
    pub ticks_crossed: u32,
}

/// Constant-product $x \cdot y = k$ (`Uniswap v2`) Automated Market Maker pool.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ConstantProductPool {
    /// Base-asset (`token0`) reserve $x > 0$.
    pub reserve0: f64,
    /// Quote-asset (`token1`) reserve $y > 0$.
    pub reserve1: f64,
    /// Proportional swap fee in tenths-of-bps (`300 = 30.0 bps = 0.30%`).
    pub fee_bps: Bps,
}

impl ConstantProductPool {
    /// Validates and constructs a [`ConstantProductPool`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if reserves are non-positive or `fee_bps` lies outside `[0, 100%)`.
    pub fn new(reserve0: f64, reserve1: f64, fee_bps: Bps) -> Result<Self> {
        if !(reserve0 > 0.0 && reserve0.is_finite() && reserve1 > 0.0 && reserve1.is_finite()) {
            return Err(Error::invalid(
                "amm_v2.reserves",
                "reserves must be finite and > 0",
            ));
        }
        let fee = fee_bps.as_fraction();
        if !(0.0..1.0).contains(&fee) {
            return Err(Error::invalid(
                "amm_v2.fee_bps",
                "fee fraction must lie in [0, 1)",
            ));
        }
        Ok(Self {
            reserve0,
            reserve1,
            fee_bps,
        })
    }

    /// Marginal spot price $P = y / x$ (`token1` per unit `token0`).
    #[must_use]
    pub fn spot_price(&self) -> f64 {
        self.reserve1 / self.reserve0
    }

    /// Executes an exact-input swap (`zero_for_one = true` sells `token0` for `token1`).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `amount_in <= 0`.
    pub fn swap_exact_in(&mut self, zero_for_one: bool, amount_in: f64) -> Result<AmmSwapOutcome> {
        if !(amount_in > 0.0 && amount_in.is_finite()) {
            return Err(Error::invalid(
                "amm_v2.amount_in",
                "amount_in must be finite and > 0",
            ));
        }
        let pre_spot = self.spot_price();
        let fee_rate = self.fee_bps.as_fraction();
        let fee_paid_in = amount_in * fee_rate;
        let net_in = amount_in - fee_paid_in;

        let amount_out = if zero_for_one {
            let out = (self.reserve1 * net_in) / (self.reserve0 + net_in);
            self.reserve0 += amount_in;
            self.reserve1 -= out;
            out
        } else {
            let out = (self.reserve0 * net_in) / (self.reserve1 + net_in);
            self.reserve1 += amount_in;
            self.reserve0 -= out;
            out
        };

        let post_spot = self.spot_price();
        let exec_px = if zero_for_one {
            amount_out / amount_in
        } else {
            amount_in / amount_out.max(1e-18)
        };
        let impact_bps = if zero_for_one {
            ((pre_spot - exec_px) / pre_spot) * 10_000.0
        } else {
            ((exec_px - pre_spot) / pre_spot) * 10_000.0
        };

        Ok(AmmSwapOutcome {
            amount_in,
            amount_out,
            fee_paid_in,
            post_spot_price: post_spot,
            price_impact_bps: impact_bps,
            ticks_crossed: 0,
        })
    }
}

/// Concentrated-liquidity LP position active over `[price_lower, price_upper]` with liquidity `L`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ConcentratedRange {
    /// Strictly positive lower tick boundary price ($P_a > 0$).
    pub price_lower: f64,
    /// Strictly greater upper tick boundary price ($P_b > P_a$).
    pub price_upper: f64,
    /// Invariant liquidity parameter $L > 0$.
    pub liquidity: f64,
}

impl ConcentratedRange {
    /// Validates and constructs a [`ConcentratedRange`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if prices or liquidity are non-positive or `price_lower >= price_upper`.
    pub fn new(price_lower: f64, price_upper: f64, liquidity: f64) -> Result<Self> {
        if !(price_lower > 0.0 && price_lower.is_finite()) {
            return Err(Error::invalid("amm.price_lower", "must be finite and > 0"));
        }
        if !(price_upper > price_lower && price_upper.is_finite()) {
            return Err(Error::invalid(
                "amm.price_upper",
                "must be finite and strictly greater than price_lower",
            ));
        }
        if !(liquidity > 0.0 && liquidity.is_finite()) {
            return Err(Error::invalid("amm.liquidity", "must be finite and > 0"));
        }
        Ok(Self {
            price_lower,
            price_upper,
            liquidity,
        })
    }

    /// Real base-token (`token0`) holdings $x(P)$ at spot price `spot_price`.
    #[must_use]
    pub fn token0_holdings(&self, spot_price: f64) -> f64 {
        let p = spot_price.clamp(self.price_lower, self.price_upper);
        let sqrt_p = libm::sqrt(p);
        let sqrt_pb = libm::sqrt(self.price_upper);
        self.liquidity * (sqrt_pb - sqrt_p) / (sqrt_p * sqrt_pb)
    }

    /// Real quote-token (`token1`) holdings $y(P)$ at spot price `spot_price`.
    #[must_use]
    pub fn token1_holdings(&self, spot_price: f64) -> f64 {
        let p = spot_price.clamp(self.price_lower, self.price_upper);
        let sqrt_p = libm::sqrt(p);
        let sqrt_pa = libm::sqrt(self.price_lower);
        self.liquidity * (sqrt_p - sqrt_pa)
    }

    /// Total mark-to-market LP position value $V(P) = P \cdot x(P) + y(P)$ in `token1` units.
    #[must_use]
    pub fn value_in_token1(&self, spot_price: f64) -> f64 {
        spot_price * self.token0_holdings(spot_price) + self.token1_holdings(spot_price)
    }

    /// Option-equivalent LP delta $\Delta_{\text{LP}}(P) = \partial V / \partial P = x(P)$.
    #[must_use]
    pub fn lp_delta(&self, spot_price: f64) -> f64 {
        self.token0_holdings(spot_price)
    }

    /// Option-equivalent LP gamma $\Gamma_{\text{LP}}(P) = \partial^2 V / \partial P^2 = -\frac{1}{2} L P^{-3/2}$
    /// for $P \in (P_a, P_b)$ (`0.0` outside the active range).
    #[must_use]
    pub fn lp_gamma(&self, spot_price: f64) -> f64 {
        if spot_price <= self.price_lower || spot_price >= self.price_upper {
            0.0
        } else {
            -0.5 * self.liquidity / (spot_price * libm::sqrt(spot_price))
        }
    }
}

/// Instantaneous annualized Loss-Versus-Rebalancing (`LVR`) rate in quote-currency units per year
/// for an in-range concentrated-liquidity position under diffusive volatility `annual_vol`.
///
/// For `Uniswap v3` in-range liquidity $L$ at price $P \in (P_a, P_b)$, $x'(P) = -\frac{1}{2} L P^{-3/2}$,
/// yielding $\text{LVR}(P) = \frac{\sigma^2 P^2}{2} |x'(P)| = \frac{\sigma^2}{4} L \sqrt{P}$.
#[must_use]
pub fn instantaneous_lvr_rate(range: &ConcentratedRange, spot_price: f64, annual_vol: f64) -> f64 {
    if spot_price <= range.price_lower || spot_price >= range.price_upper || annual_vol <= 0.0 {
        return 0.0;
    }
    0.25 * annual_vol * annual_vol * range.liquidity * libm::sqrt(spot_price)
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct InitializedTick {
    tick: i32,
    sqrt_price: f64,
    liquidity_net: f64,
}

/// Multi-tick concentrated-liquidity Automated Market Maker pool (`Uniswap v3/v4` swap engine).
///
/// Traverses initialized tick boundaries dynamically as large swaps consume liquidity across
/// ranges, updating $\sqrt{P}$ and active liquidity $L$ exactly at each crossed boundary.
#[derive(Debug, Clone)]
pub struct ConcentratedAmmPool {
    sqrt_price: f64,
    current_tick: i32,
    active_liquidity: f64,
    fee_bps: Bps,
    tick_spacing: i32,
    ticks: Vec<InitializedTick>,
}

impl ConcentratedAmmPool {
    /// Creates an empty [`ConcentratedAmmPool`] initialized at `initial_spot_price`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `initial_spot_price <= 0`, `tick_spacing <= 0`, or `fee_bps` invalid.
    pub fn new(initial_spot_price: f64, fee_bps: Bps, tick_spacing: i32) -> Result<Self> {
        if !(initial_spot_price > 0.0 && initial_spot_price.is_finite()) {
            return Err(Error::invalid(
                "amm_v3.spot_price",
                "must be finite and > 0",
            ));
        }
        if tick_spacing <= 0 {
            return Err(Error::invalid(
                "amm_v3.tick_spacing",
                "tick_spacing must be >= 1",
            ));
        }
        let fee = fee_bps.as_fraction();
        if !(0.0..1.0).contains(&fee) {
            return Err(Error::invalid(
                "amm_v3.fee_bps",
                "fee fraction must lie in [0, 1)",
            ));
        }
        Ok(Self {
            sqrt_price: libm::sqrt(initial_spot_price),
            current_tick: price_to_tick(initial_spot_price),
            active_liquidity: 0.0,
            fee_bps,
            tick_spacing,
            ticks: Vec::new(),
        })
    }

    /// Current marginal spot price $P = (\sqrt{P})^2$.
    #[must_use]
    pub fn spot_price(&self) -> f64 {
        self.sqrt_price * self.sqrt_price
    }

    /// Current active liquidity $L$ at the pool's spot tick.
    #[must_use]
    pub const fn active_liquidity(&self) -> f64 {
        self.active_liquidity
    }

    /// Mints concentrated liquidity `liquidity_delta > 0` across `[lower_tick, upper_tick]`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if ticks are misaligned with `tick_spacing`,
    /// `lower_tick >= upper_tick`, or `liquidity_delta <= 0`.
    pub fn mint_range(
        &mut self,
        lower_tick: i32,
        upper_tick: i32,
        liquidity_delta: f64,
    ) -> Result<()> {
        if lower_tick >= upper_tick {
            return Err(Error::invalid(
                "amm_v3.ticks",
                "lower_tick must be < upper_tick",
            ));
        }
        if lower_tick % self.tick_spacing != 0 || upper_tick % self.tick_spacing != 0 {
            return Err(Error::invalid(
                "amm_v3.tick_spacing",
                "range ticks must be integer multiples of tick_spacing",
            ));
        }
        if !(liquidity_delta > 0.0 && liquidity_delta.is_finite()) {
            return Err(Error::invalid(
                "amm_v3.liquidity",
                "liquidity_delta must be > 0",
            ));
        }

        self.upsert_tick(lower_tick, liquidity_delta);
        self.upsert_tick(upper_tick, -liquidity_delta);

        let lower_sqrt = tick_to_sqrt_price(lower_tick);
        let upper_sqrt = tick_to_sqrt_price(upper_tick);
        if self.sqrt_price >= lower_sqrt && self.sqrt_price < upper_sqrt {
            self.active_liquidity += liquidity_delta;
        }
        Ok(())
    }

    fn upsert_tick(&mut self, tick: i32, delta_net: f64) {
        match self.ticks.binary_search_by_key(&tick, |t| t.tick) {
            Ok(idx) => {
                self.ticks[idx].liquidity_net += delta_net;
                if self.ticks[idx].liquidity_net.abs() < 1e-15 {
                    let _ = self.ticks.remove(idx);
                }
            }
            Err(idx) => {
                self.ticks.insert(
                    idx,
                    InitializedTick {
                        tick,
                        sqrt_price: tick_to_sqrt_price(tick),
                        liquidity_net: delta_net,
                    },
                );
            }
        }
    }

    /// Executes a multi-tick exact-input swap (`zero_for_one = true` sells `token0` for `token1`,
    /// pushing $\sqrt{P}$ downward across initialized tick boundaries; `false` buys `token0`,
    /// pushing $\sqrt{P}$ upward).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `amount_in <= 0` or the pool runs out of liquidity before
    /// filling the swap.
    pub fn swap_exact_in(&mut self, zero_for_one: bool, amount_in: f64) -> Result<AmmSwapOutcome> {
        if !(amount_in > 0.0 && amount_in.is_finite()) {
            return Err(Error::invalid(
                "amm_v3.amount_in",
                "amount_in must be finite and > 0",
            ));
        }
        let pre_spot = self.spot_price();
        let fee_rate = self.fee_bps.as_fraction();
        let one_minus_fee = 1.0 - fee_rate;

        let mut rem_gross_in = amount_in;
        let mut total_out = 0.0_f64;
        let mut total_fee = 0.0_f64;
        let mut crossed = 0_u32;

        while rem_gross_in > 1e-15 {
            let boundary_idx = if zero_for_one {
                self.ticks
                    .iter()
                    .rposition(|t| t.sqrt_price < self.sqrt_price)
                    .or_else(|| {
                        self.ticks
                            .iter()
                            .rposition(|t| (t.sqrt_price - self.sqrt_price).abs() <= 1e-15)
                    })
            } else {
                self.ticks
                    .iter()
                    .position(|t| t.sqrt_price > self.sqrt_price)
            };

            let Some(b_idx) = boundary_idx else {
                return Err(Error::invalid(
                    "amm_v3.liquidity",
                    "swap exhausted all initialized concentrated-liquidity ranges",
                ));
            };
            if self.active_liquidity <= 1e-15 {
                return Err(Error::invalid(
                    "amm_v3.active_liquidity",
                    "zero active liquidity in current tick interval",
                ));
            }

            let target_sqrt = self.ticks[b_idx].sqrt_price;
            let net_avail_in = rem_gross_in * one_minus_fee;

            if zero_for_one {
                // dx_needed = L * (sqrt_cur - sqrt_target) / (sqrt_cur * sqrt_target)
                let max_net_dx = self.active_liquidity * (self.sqrt_price - target_sqrt)
                    / (self.sqrt_price * target_sqrt);
                if net_avail_in >= max_net_dx && max_net_dx > 0.0 {
                    let gross_used = max_net_dx / one_minus_fee;
                    let step_out = self.active_liquidity * (self.sqrt_price - target_sqrt);
                    rem_gross_in = (rem_gross_in - gross_used).max(0.0);
                    total_fee += gross_used - max_net_dx;
                    total_out += step_out;
                    self.sqrt_price = target_sqrt;
                    self.current_tick = self.ticks[b_idx].tick - 1;
                    // Crossing downward left across `lower/upper` subtracts `liquidity_net`
                    self.active_liquidity -= self.ticks[b_idx].liquidity_net;
                    crossed += 1;
                } else {
                    // Partial step within current tick interval:
                    // 1/sqrt_next = 1/sqrt_cur + dx / L  => sqrt_next = (L * sqrt_cur) / (L + dx * sqrt_cur)
                    let next_sqrt = (self.active_liquidity * self.sqrt_price)
                        / (self.active_liquidity + net_avail_in * self.sqrt_price);
                    let step_out = self.active_liquidity * (self.sqrt_price - next_sqrt);
                    total_fee += rem_gross_in - net_avail_in;
                    total_out += step_out;
                    self.sqrt_price = next_sqrt;
                    self.current_tick = price_to_tick(self.spot_price());
                    rem_gross_in = 0.0;
                }
            } else {
                // dy_needed = L * (sqrt_target - sqrt_cur)
                let max_net_dy = self.active_liquidity * (target_sqrt - self.sqrt_price);
                if net_avail_in >= max_net_dy && max_net_dy > 0.0 {
                    let gross_used = max_net_dy / one_minus_fee;
                    let step_out = self.active_liquidity * (target_sqrt - self.sqrt_price)
                        / (self.sqrt_price * target_sqrt);
                    rem_gross_in = (rem_gross_in - gross_used).max(0.0);
                    total_fee += gross_used - max_net_dy;
                    total_out += step_out;
                    self.sqrt_price = target_sqrt;
                    self.current_tick = self.ticks[b_idx].tick;
                    // Crossing upward right across tick adds `liquidity_net`
                    self.active_liquidity += self.ticks[b_idx].liquidity_net;
                    crossed += 1;
                } else {
                    // Partial step within current tick interval: sqrt_next = sqrt_cur + dy / L
                    let next_sqrt = self.sqrt_price + net_avail_in / self.active_liquidity;
                    let step_out = self.active_liquidity * (next_sqrt - self.sqrt_price)
                        / (self.sqrt_price * next_sqrt);
                    total_fee += rem_gross_in - net_avail_in;
                    total_out += step_out;
                    self.sqrt_price = next_sqrt;
                    self.current_tick = price_to_tick(self.spot_price());
                    rem_gross_in = 0.0;
                }
            }
        }

        let post_spot = self.spot_price();
        let exec_px = if zero_for_one {
            total_out / amount_in
        } else {
            amount_in / total_out.max(1e-18)
        };
        let impact_bps = if zero_for_one {
            ((pre_spot - exec_px) / pre_spot) * 10_000.0
        } else {
            ((exec_px - pre_spot) / pre_spot) * 10_000.0
        };

        Ok(AmmSwapOutcome {
            amount_in,
            amount_out: total_out,
            fee_paid_in: total_fee,
            post_spot_price: post_spot,
            price_impact_bps: impact_bps,
            ticks_crossed: crossed,
        })
    }
}

/// Streaming pathwise Loss-Versus-Rebalancing (`LVR`) tracker comparing continuous delta-rebalanced
/// benchmark wealth against passive concentrated-LP mark-to-market value.
#[derive(Debug, Clone, Copy)]
pub struct LvrTracker {
    range: ConcentratedRange,
    initial_lp_value: f64,
    last_spot: f64,
    rebalancing_cash_pnl: f64,
}

impl LvrTracker {
    /// Anchors an [`LvrTracker`] for `range` at `initial_spot`.
    #[must_use]
    pub fn new(range: ConcentratedRange, initial_spot: f64) -> Self {
        Self {
            range,
            initial_lp_value: range.value_in_token1(initial_spot),
            last_spot: initial_spot,
            rebalancing_cash_pnl: 0.0,
        }
    }

    /// Steps the external CEX reference spot price to `next_spot` and returns cumulative realized
    /// `LVR = V_rebalanced(t) - V_LP(P_t) >= 0`.
    pub fn on_spot_move(&mut self, next_spot: f64) -> f64 {
        let hold_qty = self.range.lp_delta(self.last_spot);
        self.rebalancing_cash_pnl += hold_qty * (next_spot - self.last_spot);
        self.last_spot = next_spot;
        let rebalanced_wealth = self.initial_lp_value + self.rebalancing_cash_pnl;
        let lp_wealth = self.range.value_in_token1(next_spot);
        (rebalanced_wealth - lp_wealth).max(0.0)
    }
}

#[cfg(test)]
mod tests {
    use stratyx_core::{Bps, LotQty, PriceTicks, Result, Side, SymbolId};

    use crate::{
        ConcentratedAmmPool, ConcentratedRange, ConstantProductPool, L2Book, LvrTracker,
        instantaneous_lvr_rate, tick_to_price,
    };

    #[test]
    fn l2_book_computes_stoikov_microprice_and_spread() -> Result<()> {
        let sym = SymbolId::new("ESZ6")?;
        let mut book = L2Book::new(sym);
        book.set_level(Side::Buy, PriceTicks(100), LotQty(300), 12);
        book.set_level(Side::Sell, PriceTicks(102), LotQty(100), 4);
        let top = book.top_of_book();
        assert!(top.is_some());
        if let Some(bbo) = top {
            assert_eq!(bbo.spread_ticks(), 2);
            assert!((bbo.mid_ticks() - 101.0).abs() < 1e-12);
            assert!((bbo.microprice_ticks() - 101.5).abs() < 1e-12);
        }
        Ok(())
    }

    #[test]
    fn concentrated_amm_holdings_greeks_and_lvr_match_closed_form() -> Result<()> {
        let range = ConcentratedRange::new(100.0, 400.0, 1_000.0)?;
        assert!((range.token0_holdings(400.0)).abs() < 1e-12);
        assert!((range.token1_holdings(100.0)).abs() < 1e-12);
        assert!(range.lp_gamma(225.0) < 0.0);
        assert_eq!(range.lp_gamma(450.0), 0.0);

        let lvr = instantaneous_lvr_rate(&range, 225.0, 0.80);
        assert!((lvr - 2_400.0).abs() < 1e-10);

        // Pathwise LVR across a volatile round-trip price path must be strictly positive!
        let mut tracker = LvrTracker::new(range, 200.0);
        let _ = tracker.on_spot_move(240.0);
        let _ = tracker.on_spot_move(180.0);
        let realized_lvr = tracker.on_spot_move(200.0);
        assert!(realized_lvr > 0.0);
        Ok(())
    }

    #[test]
    fn v2_and_multi_tick_v3_amm_pools_traverse_tick_boundaries_accurately() -> Result<()> {
        let mut v2 = ConstantProductPool::new(100.0, 200_000.0, Bps(300))?; // 30 bps
        let out_v2 = v2.swap_exact_in(true, 1.0)?;
        assert!(out_v2.amount_out > 1_970.0 && out_v2.amount_out < 2_000.0);
        assert!(out_v2.post_spot_price < 2_000.0);

        // Multi-tick Uniswap v3 pool with overlapping ranges [-120..120] and [-240..240]
        let mut v3 = ConcentratedAmmPool::new(1.0, Bps(50), 60)?; // 5 bps fee, spacing 60
        v3.mint_range(-120, 120, 10_000.0)?;
        v3.mint_range(-240, 240, 5_000.0)?;
        assert!((v3.active_liquidity() - 15_000.0).abs() < 1e-9);

        // Push price above tick +120 boundary so active liquidity drops from 15,000 to 5,000!
        let out_up = v3.swap_exact_in(false, 120.0)?;
        assert!(out_up.ticks_crossed >= 1);
        assert!(out_up.post_spot_price > tick_to_price(120));
        assert!((v3.active_liquidity() - 5_000.0).abs() < 1e-9);
        Ok(())
    }
}
