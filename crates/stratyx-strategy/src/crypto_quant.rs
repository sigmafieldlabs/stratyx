//! Crypto Perpetual Funding/Basis MM, DeFi `Uniswap v3` Active LP + CEX Delta-Hedger, Kalman/TSMOM
//! quantitative alpha kernels, and Action-Shielded Reinforcement Learning policy wrapper (`ST03`).

use serde::{Deserialize, Serialize};
use stratyx_book::{ConcentratedRange, LvrTracker, TopOfBook};
use stratyx_core::{Bps, LotQty, PriceTicks, Result};
use stratyx_signals::KalmanPairFilter;

use crate::market_making::QuotePair;

/// Crypto Perpetual Market Maker & Spot-Perp Cash-and-Carry Basis Controller (`ST03`).
#[derive(Debug, Clone, Copy)]
pub struct PerpFundingBasisQuoter {
    half_spread_ticks: f64,
    funding_skew_gain: f64,
    min_arb_annual_bps: f64,
}

impl PerpFundingBasisQuoter {
    /// Constructs a [`PerpFundingBasisQuoter`].
    #[must_use]
    pub const fn new(
        half_spread_ticks: f64,
        funding_skew_gain: f64,
        min_arb_annual_bps: f64,
    ) -> Self {
        Self {
            half_spread_ticks,
            funding_skew_gain,
            min_arb_annual_bps,
        }
    }

    /// Computes funding-skewed perpetual [`QuotePair`] and cash-and-carry basis trade signal
    /// (`+1` = Buy Spot / Short Perp when positive funding annualized > hurdle; `-1` = reverse; `0` = hold).
    ///
    /// Note: when predicted 8-hour `funding_rate > 0` (longs pay shorts), reservation price shifts
    /// upward/downward to attract short fills that collect positive funding carry!
    #[must_use]
    pub fn quote_and_basis_signal(
        &self,
        spot_mid_ticks: f64,
        perp_mid_ticks: f64,
        predicted_8h_funding_rate: f64,
    ) -> (QuotePair, i8) {
        // Positive funding means shorts earn carry -> lower ask slightly to accumulate short perp!
        let skew = -self.funding_skew_gain * predicted_8h_funding_rate * perp_mid_ticks;
        let center = perp_mid_ticks + skew;
        let hs = self.half_spread_ticks.max(0.5);
        let bid = libm::floor(center - hs) as i64;
        let ask = (libm::ceil(center + hs) as i64).max(bid + 1);

        let annual_funding_bps = predicted_8h_funding_rate * 3.0 * 365.0 * 10_000.0;
        let basis_bps = ((perp_mid_ticks - spot_mid_ticks) / spot_mid_ticks.max(1.0)) * 10_000.0;
        let carry_signal = if annual_funding_bps >= self.min_arb_annual_bps && basis_bps >= 0.0 {
            1 // Long Spot + Short Perp cash-and-carry!
        } else if annual_funding_bps <= -self.min_arb_annual_bps && basis_bps <= 0.0 {
            -1 // Short Spot + Long Perp reverse cash-and-carry!
        } else {
            0
        };

        (
            QuotePair {
                bid_ticks: PriceTicks(bid),
                ask_ticks: PriceTicks(ask),
            },
            carry_signal,
        )
    }
}

/// Active `Uniswap v3/v4` Concentrated-Liquidity LP Manager & CEX Perpetual Delta-Hedger (`ST03`).
#[derive(Debug, Clone, Copy)]
pub struct UniswapV3LpHedgeController {
    range: ConcentratedRange,
    lvr_tracker: LvrTracker,
    current_cex_short_qty: f64,
    hedge_band_token0: f64,
    rebalance_edge_fraction: f64,
}

impl UniswapV3LpHedgeController {
    /// Initializes an active LP + CEX delta-hedger for `range` at `initial_spot`.
    #[must_use]
    pub fn new(
        range: ConcentratedRange,
        initial_spot: f64,
        hedge_band_token0: f64,
        rebalance_edge_fraction: f64,
    ) -> Self {
        let init_delta = range.lp_delta(initial_spot);
        Self {
            range,
            lvr_tracker: LvrTracker::new(range, initial_spot),
            current_cex_short_qty: init_delta,
            hedge_band_token0: hedge_band_token0.max(0.0),
            rebalance_edge_fraction: rebalance_edge_fraction.clamp(0.01, 0.45),
        }
    }

    /// Updates on `spot_price`, returning `(cex_hedge_trade_delta, should_recenter_lp_range, cumulative_realized_lvr)`.
    ///
    /// `cex_hedge_trade_delta < 0` means sell more CEX perpetuals; `> 0` means buy back CEX shorts.
    pub fn on_spot_tick(&mut self, spot_price: f64) -> (f64, bool, f64) {
        let realized_lvr = self.lvr_tracker.on_spot_move(spot_price);
        let lp_delta = self.range.lp_delta(spot_price);
        let net_delta = lp_delta - self.current_cex_short_qty;
        let hedge_trade = if net_delta.abs() > self.hedge_band_token0 {
            self.current_cex_short_qty = lp_delta;
            -net_delta
        } else {
            0.0
        };

        let width = self.range.price_upper - self.range.price_lower;
        let margin = width * self.rebalance_edge_fraction;
        let should_recenter = spot_price <= self.range.price_lower + margin
            || spot_price >= self.range.price_upper - margin;

        (hedge_trade, should_recenter, realized_lvr)
    }
}

/// Stateful Kalman Dynamic-Hedge Pairs Statistical-Arbitrage Signal Kernel (`ST03`).
#[derive(Debug, Clone, Copy)]
pub struct KalmanPairsSignal {
    filter: KalmanPairFilter,
    entry_z: f64,
    exit_z: f64,
    stop_z: f64,
    current_position_dir: i8,
}

impl KalmanPairsSignal {
    /// Constructs a [`KalmanPairsSignal`] with `0 < exit_z < entry_z < stop_z`.
    ///
    /// # Errors
    ///
    /// Propagates [`KalmanPairFilter`] validation errors.
    pub fn new(entry_z: f64, exit_z: f64, stop_z: f64) -> Result<Self> {
        let filter = KalmanPairFilter::new(1.0, 5.0, 1e-4, 1e-2)?;
        Ok(Self {
            filter,
            entry_z,
            exit_z,
            stop_z,
            current_position_dir: 0,
        })
    }

    /// Processes `(price_x, price_y)` and returns `(spread_dir, dynamic_hedge_beta, z_score)`
    /// where `spread_dir` is `+1` (long Y / short beta*X), `-1` (short Y / long beta*X), or `0` (flat).
    pub fn on_pair_prices(&mut self, price_x: f64, price_y: f64) -> (i8, f64, f64) {
        let z = self.filter.update(price_x, price_y);
        let [_alpha, beta] = self.filter.state();

        // Cointegration breakdown stop-loss guard (`|z| >= stop_z` forces flat!)
        if z.abs() >= self.stop_z {
            self.current_position_dir = 0;
        } else if self.current_position_dir == 0 {
            if z <= -self.entry_z {
                self.current_position_dir = 1;
            } else if z >= self.entry_z {
                self.current_position_dir = -1;
            }
        } else if (self.current_position_dir == 1 && z >= -self.exit_z)
            || (self.current_position_dir == -1 && z <= self.exit_z)
        {
            self.current_position_dir = 0;
        }
        (self.current_position_dir, beta, z)
    }
}

/// Volatility-Targeted Time-Series Momentum (`TSMOM`) + Carry Systematic Macro Signal (`ST03`).
#[derive(Debug, Clone, Copy)]
pub struct TsmomCarrySignal {
    target_annual_vol: f64,
    carry_weight: f64,
    max_leverage: f64,
}

impl TsmomCarrySignal {
    /// Constructs a [`TsmomCarrySignal`] blending trend sign/strength with annualized carry yield.
    #[must_use]
    pub const fn new(target_annual_vol: f64, carry_weight: f64, max_leverage: f64) -> Self {
        Self {
            target_annual_vol,
            carry_weight: carry_weight.clamp(0.0, 1.0),
            max_leverage: max_leverage.max(0.1),
        }
    }

    /// Computes target volatility-scaled weight given trailing `lookback_return`, annualized
    /// `carry_yield`, and realized `annual_vol`.
    #[must_use]
    pub fn target_weight(&self, lookback_return: f64, carry_yield: f64, annual_vol: f64) -> f64 {
        if annual_vol <= 1e-9 {
            return 0.0;
        }
        let trend_z = (lookback_return / annual_vol).clamp(-2.0, 2.0) * 0.5;
        let carry_z = (carry_yield / annual_vol).clamp(-2.0, 2.0) * 0.5;
        let blended_signal = (1.0 - self.carry_weight) * trend_z + self.carry_weight * carry_z;
        let raw_w = blended_signal * (self.target_annual_vol / annual_vol);
        raw_w.clamp(-self.max_leverage, self.max_leverage)
    }
}

/// Unconstrained continuous action proposed by a Reinforcement Learning (`PPO`/`SAC`) policy network.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct RawRlQuoteAction {
    /// Proposed bid offset below mid in ticks (RL networks may accidentally emit negative/crossing values!).
    pub raw_bid_offset_ticks: f64,
    /// Proposed ask offset above mid in ticks.
    pub raw_ask_offset_ticks: f64,
    /// Proposed order size fraction in `[0, 1]` (or out-of-bounds raw network logit).
    pub raw_size_fraction: f64,
}

/// Guaranteed-safe `PostOnly`-compatible quote decision emitted by [`ActionShieldedRlPolicy`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ShieldedQuoteDecision {
    /// Clamped non-crossing passive bid and ask ticks.
    pub quotes: QuotePair,
    /// Safe bid size in lots (`0` when long inventory limit reached).
    pub bid_qty: LotQty,
    /// Safe ask size in lots (`0` when short inventory limit reached).
    pub ask_qty: LotQty,
}

/// Action-Shielded Reinforcement Learning wrapper projecting raw neural-net actions onto hard
/// `PostOnly` non-crossing BBO, price-collar, and inventory-cap safety invariants (`ST03`).
#[derive(Debug, Clone, Copy)]
pub struct ActionShieldedRlPolicy {
    max_order_qty: LotQty,
    max_inventory_qty: LotQty,
    collar_bps: Bps,
}

impl ActionShieldedRlPolicy {
    /// Creates an [`ActionShieldedRlPolicy`] safety shield.
    #[must_use]
    pub const fn new(max_order_qty: LotQty, max_inventory_qty: LotQty, collar_bps: Bps) -> Self {
        Self {
            max_order_qty,
            max_inventory_qty,
            collar_bps,
        }
    }

    /// Projects unconstrained `raw` RL outputs onto a guaranteed non-crossing, collar-safe,
    /// inventory-bounded [`ShieldedQuoteDecision`].
    #[must_use]
    pub fn project(
        &self,
        bbo: TopOfBook,
        current_inventory: LotQty,
        raw: RawRlQuoteAction,
    ) -> ShieldedQuoteDecision {
        let mid = bbo.mid_ticks();
        let max_dev = (mid * self.collar_bps.as_fraction()).max(2.0);

        let safe_bid_off = raw.raw_bid_offset_ticks.clamp(0.5, max_dev);
        let safe_ask_off = raw.raw_ask_offset_ticks.clamp(0.5, max_dev);

        // Enforce strict Post-Only non-crossing against live BBO (`bid < best_ask`, `ask > best_bid`)
        let raw_bid = libm::floor(mid - safe_bid_off) as i64;
        let raw_ask = libm::ceil(mid + safe_ask_off) as i64;
        let bid = raw_bid.min(bbo.ask.price.0 - 1);
        let ask = raw_ask.max(bbo.bid.price.0 + 1).max(bid + 1);

        let base_qty =
            libm::round((self.max_order_qty.0 as f64) * raw.raw_size_fraction.clamp(0.0, 1.0))
                as i64;
        let rem_long_room = (self.max_inventory_qty.0 - current_inventory.0).max(0);
        let rem_short_room = (self.max_inventory_qty.0 + current_inventory.0).max(0);

        ShieldedQuoteDecision {
            quotes: QuotePair {
                bid_ticks: PriceTicks(bid),
                ask_ticks: PriceTicks(ask),
            },
            bid_qty: LotQty(base_qty.min(rem_long_room)),
            ask_qty: LotQty(base_qty.min(rem_short_room)),
        }
    }
}

#[cfg(test)]
mod tests {
    use stratyx_book::{BookLevel, ConcentratedRange, TopOfBook};
    use stratyx_core::{
        Bps, LotQty, OptionContractSpec, OptionRight, PriceTicks, Result, SettlementStyle,
        SymbolId, UnixNanos,
    };
    use stratyx_data::{OptionChainSnapshot, OptionQuote};
    use stratyx_oms::PortfolioGreeks;

    use crate::{
        ActionShieldedRlPolicy, GlftQuoteEngine, GlftQuoteParams, OptionsChainQuoter,
        OptionsMmConfig, PerpFundingBasisQuoter, RawRlQuoteAction, SviSmileSurface,
        UniswapV3LpHedgeController, apply_quote_hysteresis, whalley_wilmott_hedge_band,
    };

    #[test]
    fn glft_hysteresis_svi_options_mm_mmp_and_whalley_wilmott_work() -> Result<()> {
        let glft = GlftQuoteEngine::new(GlftQuoteParams {
            gamma: 0.05,
            sigma_ticks: 2.0,
            intensity_a: 10.0,
            kappa: 1.5,
            max_inventory_lots: 100.0,
        })?;
        let (eb, ea, q0) = glft.quote_with_caps(10_000.0, 100.0, 1.0);
        assert!(!eb && ea); // At +max_inventory, bid is disabled while ask works to shed inventory!
        let hq = apply_quote_hysteresis(Some(q0), q0, 2);
        assert_eq!(hq, q0);

        let spx = SymbolId::new("SPX")?;
        let opt_sym = SymbolId::new("SPXC5800")?;
        let svi = SviSmileSurface::new(5_800.0, UnixNanos(0), 0.01, 0.15, -0.4, 0.0, 0.20)?;
        let chain = OptionChainSnapshot {
            underlying: spx,
            timestamp_ns: UnixNanos(0),
            underlying_mid_ticks: 5_800.0,
            quotes: vec![OptionQuote {
                option_symbol: opt_sym,
                contract: OptionContractSpec {
                    underlying: spx,
                    strike_ticks: PriceTicks(5_800),
                    expiry_ns: UnixNanos(30 * 86_400 * 1_000_000_000),
                    right: OptionRight::Call,
                    settlement: SettlementStyle::EuropeanCash,
                },
                bid: PriceTicks(110),
                ask: PriceTicks(115),
                bid_qty: LotQty(20),
                ask_qty: LotQty(20),
                mark_iv: Some(0.18),
            }],
        };

        let mut mm = OptionsChainQuoter::new(
            OptionsMmConfig {
                min_half_spread_vol: 0.005,
                vega_skew_coeff: 0.0001,
                pin_risk_moneyness_band: 0.005,
                delta_hedge_band_lots: 10.0,
                mmp_max_delta_burst: 50.0,
            },
            0.04,
        );
        let (quotes, hedge) = mm.quote_chain(
            &chain,
            &svi,
            PortfolioGreeks {
                delta: 25.0,
                gamma: 0.5,
                vega: 10.0,
                theta: -12.0,
            },
        );
        assert_eq!(quotes.len(), 1);
        assert!(quotes[0].prices.ask_ticks > quotes[0].prices.bid_ticks);
        assert!((hedge + 25.0).abs() < 1e-9);
        assert!(whalley_wilmott_hedge_band(5_800.0, 0.5, 0.0002, 0.05, 0.99) > 0.0);

        // Trip Mass-Quote Protection (`MMP`) -> quotes immediately pull to empty!
        assert!(mm.record_option_fill_delta(60.0));
        let (pulled, _) = mm.quote_chain(&chain, &svi, PortfolioGreeks::default());
        assert!(pulled.is_empty());
        Ok(())
    }

    #[test]
    fn perp_basis_uniswap_lp_hedger_and_rl_action_shield_enforce_invariants() -> Result<()> {
        let perp_mm = PerpFundingBasisQuoter::new(2.0, 50.0, 100.0);
        let (pq, carry_sig) = perp_mm.quote_and_basis_signal(50_000.0, 50_050.0, 0.0003);
        assert!(pq.ask_ticks > pq.bid_ticks);
        assert_eq!(carry_sig, 1);

        let range = ConcentratedRange::new(2_500.0, 3_500.0, 10_000.0)?;
        let mut lp_ctrl = UniswapV3LpHedgeController::new(range, 3_000.0, 0.01, 0.10);
        let (hedge_delta, recenter, lvr) = lp_ctrl.on_spot_tick(3_450.0);
        assert!(hedge_delta != 0.0);
        assert!(recenter);
        assert!(lvr >= 0.0);

        // RL network outputs reckless negative/crossing offsets (-10 ticks) while at +max_inventory!
        let shield = ActionShieldedRlPolicy::new(LotQty(50), LotQty(100), Bps::from_whole_bps(50));
        let bbo = TopOfBook {
            bid: BookLevel {
                price: PriceTicks(10_000),
                total_qty: LotQty(200),
                order_count: 3,
            },
            ask: BookLevel {
                price: PriceTicks(10_002),
                total_qty: LotQty(200),
                order_count: 3,
            },
        };
        let safe = shield.project(
            bbo,
            LotQty(100), // Already at +max_inventory!
            RawRlQuoteAction {
                raw_bid_offset_ticks: -10.0,
                raw_ask_offset_ticks: -10.0,
                raw_size_fraction: 2.5,
            },
        );
        assert!(safe.quotes.bid_ticks < bbo.ask.price);
        assert!(safe.quotes.ask_ticks > bbo.bid.price);
        assert_eq!(safe.bid_qty, LotQty::ZERO); // Shield blocks further long accumulation!
        assert_eq!(safe.ask_qty, LotQty(50));
        Ok(())
    }
}
