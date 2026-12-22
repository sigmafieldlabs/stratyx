//! Cartea–Jaimungal tactical child-order pegger and Dark / Inverted / Lit Multi-Venue Smart Order
//! Router (`SOR`, `EX02`).

use serde::{Deserialize, Serialize};
use stratyx_book::TopOfBook;
use stratyx_core::{Bps, FeeSchedule, LiquidityRole, LotQty, PriceTicks, Side, VenueId};

/// Tactical child-order placement decision emitted by [`CarteaJaimungalPegger`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum ChildPlacementTactic {
    /// Rest passively at the primary same-side BBO to capture spread & maker rebate.
    PassivePrimaryPeg,
    /// Rest non-displayed at the NBBO midpoint inside a low-toxicity dark pool.
    DarkMidpointPeg,
    /// Cross the spread aggressively via `IOC` sweep to prevent adverse drift or schedule lag.
    AggressiveSpreadCross,
}

/// Real-time microstructure state supplied to [`CarteaJaimungalPegger::decide`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TacticalPegInput {
    /// Parent order direction.
    pub side: Side,
    /// Consolidated top-of-book (`NBBO`).
    pub nbbo: TopOfBook,
    /// Fraction of slice time horizon elapsed (`[0.0, 1.0]`).
    pub slice_time_elapsed_frac: f64,
    /// Fraction of slice target quantity already filled (`[0.0, 1.0]`).
    pub slice_qty_filled_frac: f64,
    /// Whether an eligible low-toxicity dark midpoint venue is available.
    pub dark_pool_available: bool,
}

/// Cartea–Jaimungal queue- and microprice-aware tactical child placement controller (`EX02`).
#[derive(Debug, Clone, Copy)]
pub struct CarteaJaimungalPegger {
    urgency_catchup_threshold: f64,
    adverse_microprice_threshold: f64,
    wide_spread_dark_ticks: i64,
}

impl Default for CarteaJaimungalPegger {
    fn default() -> Self {
        Self {
            urgency_catchup_threshold: 0.25,
            adverse_microprice_threshold: 0.35,
            wide_spread_dark_ticks: 2,
        }
    }
}

impl CarteaJaimungalPegger {
    /// Constructs a [`CarteaJaimungalPegger`].
    #[must_use]
    pub const fn new(
        urgency_catchup_threshold: f64,
        adverse_microprice_threshold: f64,
        wide_spread_dark_ticks: i64,
    ) -> Self {
        Self {
            urgency_catchup_threshold,
            adverse_microprice_threshold,
            wide_spread_dark_ticks,
        }
    }

    /// Selects [`ChildPlacementTactic`] from schedule lag, Stoikov microprice pressure, and spread width.
    #[must_use]
    pub fn decide(&self, input: &TacticalPegInput) -> ChildPlacementTactic {
        let lag = input.slice_time_elapsed_frac - input.slice_qty_filled_frac;
        if lag >= self.urgency_catchup_threshold || input.slice_time_elapsed_frac >= 0.95 {
            return ChildPlacementTactic::AggressiveSpreadCross;
        }

        // Adverse queue-imbalance pressure: when buying and bid queue >> ask queue (`imb > +threshold`),
        // ask is about to lift away -> cross immediately before paying +1 tick!
        let imb = input.nbbo.queue_imbalance();
        let adverse_pressure = (input.side.sign() as f64) * imb;
        if adverse_pressure >= self.adverse_microprice_threshold {
            return ChildPlacementTactic::AggressiveSpreadCross;
        }

        if input.dark_pool_available && input.nbbo.spread_ticks() >= self.wide_spread_dark_ticks {
            return ChildPlacementTactic::DarkMidpointPeg;
        }

        ChildPlacementTactic::PassivePrimaryPeg
    }
}

/// Point-in-time venue quote, fee, and dark-pool toxicity snapshot fed into [`SmartOrderRouter`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct VenueQuoteSnapshot {
    /// Venue identifier.
    pub venue: VenueId,
    /// Available executable price on the target side (`ask` when buying, `bid` when selling; midpoint for dark).
    pub executable_price: PriceTicks,
    /// Displayed lit depth or historical estimated dark-midpoint liquidity in lots.
    pub available_qty: LotQty,
    /// Venue fee/rebate schedule.
    pub fees: FeeSchedule,
    /// `true` if liquidity rests in a non-displayed dark midpoint pool.
    pub is_dark_midpoint: bool,
}

/// Child slice allocated to a single venue by [`SmartOrderRouter`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct RoutedSlice {
    /// Target venue.
    pub venue: VenueId,
    /// Limit price assigned to the child order.
    pub limit_price: PriceTicks,
    /// Allocated quantity in lots.
    pub qty: LotQty,
    /// Minimum Acceptable Quantity (`MAQ`) anti-gaming floor (`0` on lit sweeps, `> 0` in dark pools).
    pub min_acceptable_qty: LotQty,
    /// Net effective all-in price in tick units after fee/rebate and dark toxicity adjustment.
    pub net_effective_ticks: f64,
}

/// Routing policy governing Dark Pool `MAQ` anti-gaming floors and adverse-markout penalties.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct HybridSorConfig {
    /// Fraction of dark-pool child slice enforced as `MAQ` (`0.25` = 25% minimum fill size).
    pub dark_maq_fraction: f64,
    /// Expected post-fill adverse selection penalty applied to dark-pool fills (`Bps`).
    pub dark_toxicity_penalty_bps: Bps,
    /// Maximum share of parent slice routed to dark pools before sweeping lit NBBO (`[0.0, 1.0]`).
    pub max_dark_allocation_share: f64,
}

impl Default for HybridSorConfig {
    fn default() -> Self {
        Self {
            dark_maq_fraction: 0.25,
            dark_toxicity_penalty_bps: Bps(10), // 1.0 bps adverse markout penalty
            max_dark_allocation_share: 0.50,
        }
    }
}

/// Stateless fee-, rebate-, and dark-toxicity-aware Smart Order Router (`SOR`, `EX02`).
#[derive(Debug, Clone, Copy, Default)]
pub struct SmartOrderRouter;

impl SmartOrderRouter {
    /// Allocates an aggressive sweep of `desired_qty` across `venues`, ranking venues by best
    /// all-in fee/rebate-adjusted effective price.
    #[must_use]
    pub fn route_sweep(
        side: Side,
        desired_qty: LotQty,
        venues: &[VenueQuoteSnapshot],
    ) -> Vec<RoutedSlice> {
        Self::route_hybrid(
            side,
            desired_qty,
            venues,
            &HybridSorConfig {
                dark_maq_fraction: 0.0,
                dark_toxicity_penalty_bps: Bps(0),
                max_dark_allocation_share: 1.0,
            },
        )
    }

    /// Allocates `desired_qty` across Dark Midpoint, Inverted Taker-Rebate, and Lit Maker-Taker
    /// venues using `cfg` (`MAQ` anti-gaming floor + dark adverse-selection penalty + dark cap).
    #[must_use]
    pub fn route_hybrid(
        side: Side,
        desired_qty: LotQty,
        venues: &[VenueQuoteSnapshot],
        cfg: &HybridSorConfig,
    ) -> Vec<RoutedSlice> {
        if desired_qty.0 <= 0 || venues.is_empty() {
            return Vec::new();
        }
        let dark_tox = cfg.dark_toxicity_penalty_bps.as_fraction();
        let max_dark_lots =
            libm::floor((desired_qty.0 as f64) * cfg.max_dark_allocation_share.clamp(0.0, 1.0))
                as i64;

        let mut ranked: Vec<(f64, &VenueQuoteSnapshot)> = venues
            .iter()
            .filter(|v| v.available_qty.0 > 0)
            .map(|v| {
                let raw = v.executable_price.0 as f64;
                let taker_rate = v.fees.rate_for(LiquidityRole::Taker);
                let penalty = if v.is_dark_midpoint { dark_tox } else { 0.0 };
                let eff = match side {
                    Side::Buy => raw * (1.0 + taker_rate + penalty),
                    Side::Sell => raw * (1.0 - taker_rate - penalty),
                };
                (eff, v)
            })
            .collect();

        ranked.sort_by(|(a_eff, a_v), (b_eff, b_v)| match side {
            Side::Buy => a_eff
                .total_cmp(b_eff)
                .then_with(|| a_v.venue.0.cmp(&b_v.venue.0)),
            Side::Sell => b_eff
                .total_cmp(a_eff)
                .then_with(|| a_v.venue.0.cmp(&b_v.venue.0)),
        });

        let mut remaining = desired_qty.0;
        let mut dark_used = 0_i64;
        let mut allocations = Vec::with_capacity(ranked.len());

        for (eff, v) in ranked {
            if remaining <= 0 {
                break;
            }
            let cap = if v.is_dark_midpoint {
                (max_dark_lots - dark_used).max(0).min(v.available_qty.0)
            } else {
                v.available_qty.0
            };
            let take = remaining.min(cap);
            if take <= 0 {
                continue;
            }
            let maq = if v.is_dark_midpoint && cfg.dark_maq_fraction > 0.0 {
                LotQty((libm::ceil((take as f64) * cfg.dark_maq_fraction) as i64).clamp(1, take))
            } else {
                LotQty::ZERO
            };
            if v.is_dark_midpoint {
                dark_used += take;
            }
            remaining -= take;
            allocations.push(RoutedSlice {
                venue: v.venue,
                limit_price: v.executable_price,
                qty: LotQty(take),
                min_acceptable_qty: maq,
                net_effective_ticks: eff,
            });
        }
        allocations
    }
}

#[cfg(test)]
mod tests {
    use stratyx_book::{BookLevel, TopOfBook};
    use stratyx_core::{Bps, FeeSchedule, LotQty, PriceTicks, Result, Side, VenueId};

    use crate::{
        BoundedPovConfig, BoundedPovController, CarteaJaimungalPegger, ChildPlacementTactic,
        HybridSorConfig, MultiLegSpreadExecutor, SmartOrderRouter, SpreadLegQuote,
        TacticalPegInput, VenueQuoteSnapshot, almgren_chriss_alpha_tilted_schedule,
        almgren_chriss_inventory_schedule, equity_u_shape_volume_profile,
        obizhaeva_wang_inventory_schedule, obizhaeva_wang_schedule, vwap_inventory_schedule,
    };

    #[test]
    fn trajectories_alpha_tilt_u_shape_vwap_pov_and_spread_executor_pass() -> Result<()> {
        let base = almgren_chriss_inventory_schedule(1_000.0, 100.0, 4, 0.02, 1e-4, 1e-3)?;
        let tilted =
            almgren_chriss_alpha_tilted_schedule(1_000.0, 100.0, 4, 0.02, 1e-4, 1e-3, 0.02)?;
        // Positive adverse drift front-loads execution (`remaining` lower at step 1)
        assert!(tilted[1] < base[1]);

        let u_prof = equity_u_shape_volume_profile(5, 1.2)?;
        assert!(u_prof[0] > u_prof[2] && u_prof[4] > u_prof[2]); // Open & close > midday!
        let vwap_path = vwap_inventory_schedule(1_000.0, &u_prof)?;
        assert_eq!(vwap_path.len(), 6);
        assert!((vwap_path[5]).abs() < 1e-12);

        let ow = obizhaeva_wang_schedule(1_000.0, 10.0, 0.2)?;
        let ow_path = obizhaeva_wang_inventory_schedule(1_000.0, 10.0, 5, 0.2)?;
        assert!(ow.initial_impulse > 200.0);
        assert_eq!(ow_path.len(), 6);

        let mut pov = BoundedPovController::new(
            BoundedPovConfig {
                target_rate: 0.10,
                min_rate: 0.02,
                max_rate: 0.25,
            },
            LotQty(100),
        )?;
        let s1 = pov.next_slice(LotQty(300), 1.0);
        assert_eq!(s1, LotQty(30));

        // Vertical Call Spread: Buy K1, Sell K2 (K2 bid = 420 -> to pay <= 180 net, passive K1 bid <= 600)
        let spread_exec = MultiLegSpreadExecutor::new(180.0, 5.0);
        let hedge = [SpreadLegQuote {
            side: Side::Sell,
            ratio: 1,
            bid_ticks: PriceTicks(420),
            ask_ticks: PriceTicks(425),
        }];
        assert_eq!(spread_exec.implied_anchor_bid(&hedge), PriceTicks(600));
        assert!(!spread_exec.requires_bailout_sweep(PriceTicks(600), &hedge));
        Ok(())
    }

    #[test]
    fn tactical_pegger_and_hybrid_dark_inverted_lit_sor_allocate_optimally() {
        let pegger = CarteaJaimungalPegger::default();
        let wide_bbo = TopOfBook {
            bid: BookLevel {
                price: PriceTicks(10_000),
                total_qty: LotQty(100),
                order_count: 2,
            },
            ask: BookLevel {
                price: PriceTicks(10_004),
                total_qty: LotQty(100),
                order_count: 2,
            },
        };
        assert_eq!(
            pegger.decide(&TacticalPegInput {
                side: Side::Buy,
                nbbo: wide_bbo,
                slice_time_elapsed_frac: 0.2,
                slice_qty_filled_frac: 0.2,
                dark_pool_available: true,
            }),
            ChildPlacementTactic::DarkMidpointPeg
        );

        let dark_mid = VenueQuoteSnapshot {
            venue: VenueId(10),
            executable_price: PriceTicks(10_005), // 5 ticks (5.0 bps) cheaper than lit ask!
            available_qty: LotQty(200),
            fees: FeeSchedule {
                maker_bps: Bps(0),
                taker_bps: Bps(10),
            },
            is_dark_midpoint: true,
        };
        let inverted = VenueQuoteSnapshot {
            venue: VenueId(2),
            executable_price: PriceTicks(10_010),
            available_qty: LotQty(100),
            fees: FeeSchedule {
                maker_bps: Bps(25),
                taker_bps: Bps(-15),
            },
            is_dark_midpoint: false,
        };
        let lit = VenueQuoteSnapshot {
            venue: VenueId(1),
            executable_price: PriceTicks(10_010),
            available_qty: LotQty(200),
            fees: FeeSchedule {
                maker_bps: Bps(-20),
                taker_bps: Bps(30),
            },
            is_dark_midpoint: false,
        };

        let slices = SmartOrderRouter::route_hybrid(
            Side::Buy,
            LotQty(200),
            &[lit, inverted, dark_mid],
            &HybridSorConfig::default(), // caps dark at 50% = 100 lots with 25% MAQ = 25 lots!
        );
        assert_eq!(slices.len(), 2);
        assert_eq!(slices[0].venue, VenueId(10));
        assert_eq!(slices[0].qty, LotQty(100));
        assert_eq!(slices[0].min_acceptable_qty, LotQty(25));
        assert_eq!(slices[1].venue, VenueId(2));
        assert_eq!(slices[1].qty, LotQty(100));
    }
}
