//! Deterministic continuous-trading matching engine (`Price-Time FIFO` & `CME Pro-Rata + Top`)
//! with `PostOnly`, `IOC`, `FOK`, `Iceberg`, `Pegged`, and `Self-Trade Prevention (STP)` semantics,
//! plus Walrasian single-price Opening/Closing Call Auction clearing (`BK03`).

use serde::{Deserialize, Serialize};
use stratyx_core::{AccountId, Error, LotQty, PriceTicks, Result, Side, VenueOrderId};

use crate::events::{OrderFlags, SelfTradePrevention, TimeInForce};
use crate::l3::{L3SlabBook, NULL_SLAB_INDEX};

/// Exchange order-matching allocation rule at a given price level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum MatchingAlgorithm {
    /// Strict Price-Time Priority (`FIFO`) standard across equities, crypto CLOBs, and equity futures.
    PriceTimeFifo,
    /// Hybrid Top-Order + Pro-Rata + FIFO remainder standard in short-term interest-rate futures.
    ProRataWithTop {
        /// Minimum size required to qualify for 100% Top-Order priority allocation.
        top_min_qty: LotQty,
        /// Minimum pro-rata allocation lot floor before rounding remainders to FIFO tail.
        pro_rata_min_alloc: LotQty,
    },
    /// Walrasian single-price Opening/Closing Call Auction maximizing matched volume.
    CallAuction,
}

/// Dynamic reference peg instruction resolved against the live order book upon order arrival.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum PegMode {
    /// Pegs passively to the same-side BBO (`best_bid` for buys, `best_ask` for sells).
    PrimaryPeg,
    /// Pegs to the integer-rounded BBO midpoint (inward-rounded to avoid involuntary crossing).
    MidpointPeg,
}

/// Inbound order submitted to [`MatchingEngine::process_order`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct IncomingOrder {
    /// Venue-assigned unique order identifier.
    pub order_id: VenueOrderId,
    /// Account identifier used for Self-Trade Prevention (`AccountId(0)` disables STP).
    pub account_id: AccountId,
    /// Order side (`Buy` or `Sell`).
    pub side: Side,
    /// Limit price cap (`None` denotes an unpriced `Market` sweep).
    pub limit_price: Option<PriceTicks>,
    /// Optional BBO peg rule.
    pub peg: Option<PegMode>,
    /// Total submitted order quantity in lots (`> 0`).
    pub qty: LotQty,
    /// Time-in-force policy (`Gtc`, `Ioc`, `Fok`, `Day`, `Gtd`).
    pub tif: TimeInForce,
    /// Execution modifiers (`post_only`, iceberg `display_qty`).
    pub flags: OrderFlags,
    /// Self-Trade Prevention mode when `account_id` matches a resting contra order.
    pub stp: SelfTradePrevention,
}

/// Atomic maker-taker execution fill emitted into caller's pre-allocated slice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct MatchFill {
    /// Resting passive order identifier.
    pub maker_order_id: VenueOrderId,
    /// Incoming aggressive order identifier.
    pub taker_order_id: VenueOrderId,
    /// Execution price in ticks (always the resting maker's limit price).
    pub price: PriceTicks,
    /// Executed quantity in lots.
    pub qty: LotQty,
    /// Aggressor side (`incoming.side`).
    pub aggressor_side: Side,
}

impl Default for MatchFill {
    fn default() -> Self {
        Self {
            maker_order_id: VenueOrderId(0),
            taker_order_id: VenueOrderId(0),
            price: PriceTicks::ZERO,
            qty: LotQty::ZERO,
            aggressor_side: Side::Buy,
        }
    }
}

/// Deterministic rejection or immediate-cancellation diagnostic emitted by [`MatchingEngine`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum MatchRejectReason {
    /// `PostOnly` (`Add-Liquidity-Only`) order would have crossed resting opposite liquidity.
    PostOnlyWouldCross,
    /// `Fill-Or-Kill` (`FOK`) order could not be 100% filled immediately.
    FokInsufficientLiquidity,
    /// Unpriced `Market` order had residual quantity when opposite book emptied.
    MarketOrderNoLiquidity,
    /// Pegged order arrived while required BBO reference side was empty.
    PegReferenceUnavailable,
    /// Incoming order canceled due to Self-Trade Prevention (`CancelNewest` / `CancelBoth` / `Decrement`).
    SelfTradePrevented,
}

/// Summary outcome returned by [`MatchingEngine::process_order`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct MatchOutcome {
    /// Cumulative quantity executed across `fills_out[..fill_count]`.
    pub filled_qty: LotQty,
    /// Quantity posted onto [`L3SlabBook`] as resting liquidity.
    pub resting_qty: LotQty,
    /// Unfilled quantity canceled or rejected.
    pub canceled_qty: LotQty,
    /// Number of [`MatchFill`] entries written into `fills_out`.
    pub fill_count: usize,
    /// Optional rejection or cancellation reason.
    pub reject_reason: Option<MatchRejectReason>,
}

#[derive(Debug, Clone, Copy)]
struct ProRataCandidate {
    order_id: VenueOrderId,
    account_id: AccountId,
    visible_qty: i64,
    alloc_qty: i64,
}

/// Allocation-free continuous matching engine operating over an [`L3SlabBook`].
///
/// Pre-allocates an internal scratch vector for `CME Pro-Rata + Top` level passes so both `FIFO`
/// and `ProRataWithTop` matching perform **zero heap allocations** in steady state.
#[derive(Debug, Clone)]
pub struct MatchingEngine {
    algorithm: MatchingAlgorithm,
    pro_rata_scratch: Vec<ProRataCandidate>,
}

impl MatchingEngine {
    /// Constructs a [`MatchingEngine`] with pre-allocated level scratch capacity `max_level_orders`.
    #[must_use]
    pub fn with_capacity(algorithm: MatchingAlgorithm, max_level_orders: usize) -> Self {
        Self {
            algorithm,
            pro_rata_scratch: Vec::with_capacity(max_level_orders.max(64)),
        }
    }

    /// Resolves effective limit price when `order.peg` is set.
    fn resolve_effective_limit(
        book: &L3SlabBook,
        order: &IncomingOrder,
    ) -> core::result::Result<Option<PriceTicks>, MatchRejectReason> {
        let Some(peg) = order.peg else {
            return Ok(order.limit_price);
        };
        let pegged = match peg {
            PegMode::PrimaryPeg => match order.side {
                Side::Buy => book.best_bid().map(|l| l.price),
                Side::Sell => book.best_ask().map(|l| l.price),
            },
            PegMode::MidpointPeg => book.top_of_book().map(|bbo| match order.side {
                Side::Buy => PriceTicks((bbo.bid.price.0 + bbo.ask.price.0) / 2),
                Side::Sell => PriceTicks((bbo.bid.price.0 + bbo.ask.price.0 + 1) / 2),
            }),
        }
        .ok_or(MatchRejectReason::PegReferenceUnavailable)?;

        let clamped = match (order.side, order.limit_price) {
            (Side::Buy, Some(cap)) => PriceTicks(pegged.0.min(cap.0)),
            (Side::Sell, Some(cap)) => PriceTicks(pegged.0.max(cap.0)),
            (_, None) => pegged,
        };
        Ok(Some(clamped))
    }

    #[inline]
    fn prices_cross(
        aggressor_side: Side,
        eff_limit: Option<PriceTicks>,
        resting_px: PriceTicks,
    ) -> bool {
        match (aggressor_side, eff_limit) {
            (_, None) => true,
            (Side::Buy, Some(lim)) => resting_px <= lim,
            (Side::Sell, Some(lim)) => resting_px >= lim,
        }
    }

    /// Matches `order` against `book`, writing fills into `fills_out` with **zero heap allocations**.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `order.qty <= 0`, `fills_out` overflows, or resting book
    /// insertion violates slab/price-window constraints.
    pub fn process_order(
        &mut self,
        book: &mut L3SlabBook,
        order: &IncomingOrder,
        fills_out: &mut [MatchFill],
    ) -> Result<MatchOutcome> {
        if order.qty.0 <= 0 {
            return Err(Error::invalid("matching.qty", "order qty must be > 0"));
        }

        let mut eff_limit = match Self::resolve_effective_limit(book, order) {
            Ok(px) => px,
            Err(reason) => {
                return Ok(MatchOutcome {
                    filled_qty: LotQty::ZERO,
                    resting_qty: LotQty::ZERO,
                    canceled_qty: order.qty,
                    fill_count: 0,
                    reject_reason: Some(reason),
                });
            }
        };

        // 1. Post-Only (Add-Liquidity-Only) pre-check & Price-to-Comply slide
        if order.flags.post_only || order.flags.post_only_slide {
            if eff_limit.is_none() {
                return Err(Error::invalid(
                    "matching.post_only",
                    "Market order cannot specify post_only = true",
                ));
            }
            if let Some((_, best_opp_px, _)) = book.best_opposite_head_slot(order.side)
                && Self::prices_cross(order.side, eff_limit, best_opp_px)
            {
                if order.flags.post_only_slide {
                    let slid = match order.side {
                        Side::Buy => PriceTicks(best_opp_px.0.saturating_sub(1).max(1)),
                        Side::Sell => PriceTicks(best_opp_px.0.saturating_add(1)),
                    };
                    eff_limit = Some(slid);
                } else {
                    return Ok(MatchOutcome {
                        filled_qty: LotQty::ZERO,
                        resting_qty: LotQty::ZERO,
                        canceled_qty: order.qty,
                        fill_count: 0,
                        reject_reason: Some(MatchRejectReason::PostOnlyWouldCross),
                    });
                }
            }
        }

        // 2. Atomic Fill-Or-Kill (FOK) liquidity pre-check prior to any book mutation
        if order.tif == TimeInForce::Fok {
            let stp_acct = if order.stp != SelfTradePrevention::None && order.account_id.0 != 0 {
                Some(order.account_id)
            } else {
                None
            };
            let avail = book.crossable_visible_qty(order.side, eff_limit, stp_acct);
            if avail < order.qty {
                return Ok(MatchOutcome {
                    filled_qty: LotQty::ZERO,
                    resting_qty: LotQty::ZERO,
                    canceled_qty: order.qty,
                    fill_count: 0,
                    reject_reason: Some(MatchRejectReason::FokInsufficientLiquidity),
                });
            }
        }

        // 3. Continuous matching loop
        let (filled_qty, stp_canceled_qty, fill_count, stp_aborted) = match self.algorithm {
            MatchingAlgorithm::PriceTimeFifo | MatchingAlgorithm::CallAuction => {
                Self::match_fifo(book, order, eff_limit, fills_out)?
            }
            MatchingAlgorithm::ProRataWithTop {
                top_min_qty,
                pro_rata_min_alloc,
            } => self.match_pro_rata(
                book,
                order,
                eff_limit,
                top_min_qty,
                pro_rata_min_alloc,
                fills_out,
            )?,
        };

        let remaining = order
            .qty
            .0
            .saturating_sub(filled_qty.0)
            .saturating_sub(stp_canceled_qty.0);

        if remaining <= 0 || stp_aborted {
            return Ok(MatchOutcome {
                filled_qty,
                resting_qty: LotQty::ZERO,
                canceled_qty: LotQty(order.qty.0.saturating_sub(filled_qty.0)),
                fill_count,
                reject_reason: if stp_aborted || stp_canceled_qty.0 > 0 {
                    Some(MatchRejectReason::SelfTradePrevented)
                } else {
                    None
                },
            });
        }

        // 4. Residual handling by TimeInForce and OrderType
        match (eff_limit, order.tif) {
            (None, _) => Ok(MatchOutcome {
                filled_qty,
                resting_qty: LotQty::ZERO,
                canceled_qty: LotQty(remaining + stp_canceled_qty.0),
                fill_count,
                reject_reason: Some(MatchRejectReason::MarketOrderNoLiquidity),
            }),
            (Some(_), TimeInForce::Ioc | TimeInForce::Fok) => Ok(MatchOutcome {
                filled_qty,
                resting_qty: LotQty::ZERO,
                canceled_qty: LotQty(remaining + stp_canceled_qty.0),
                fill_count,
                reject_reason: None,
            }),
            (Some(rest_px), TimeInForce::Gtc | TimeInForce::Day | TimeInForce::Gtd { .. }) => {
                let display_slice = order.flags.display_qty.map(|d| LotQty(d.0.min(remaining)));
                book.add_iceberg_order(
                    order.order_id,
                    order.account_id,
                    order.side,
                    rest_px,
                    LotQty(remaining),
                    display_slice,
                )?;
                Ok(MatchOutcome {
                    filled_qty,
                    resting_qty: LotQty(remaining),
                    canceled_qty: stp_canceled_qty,
                    fill_count,
                    reject_reason: None,
                })
            }
        }
    }

    fn match_fifo(
        book: &mut L3SlabBook,
        order: &IncomingOrder,
        eff_limit: Option<PriceTicks>,
        fills_out: &mut [MatchFill],
    ) -> Result<(LotQty, LotQty, usize, bool)> {
        let mut rem = order.qty.0;
        let mut filled = 0_i64;
        let mut stp_canceled = 0_i64;
        let mut n_fills = 0_usize;

        while rem > 0 {
            let Some((_, best_px, head_idx)) = book.best_opposite_head_slot(order.side) else {
                break;
            };
            if !Self::prices_cross(order.side, eff_limit, best_px) || head_idx == NULL_SLAB_INDEX {
                break;
            }
            let maker = book.node_at(head_idx);

            // Self-Trade Prevention check
            if order.stp != SelfTradePrevention::None
                && order.account_id.0 != 0
                && maker.account_id == order.account_id
            {
                let maker_total = maker.remaining_qty.0.saturating_add(maker.hidden_qty.0);
                match order.stp {
                    SelfTradePrevention::None => {}
                    SelfTradePrevention::CancelNewest => {
                        return Ok((LotQty(filled), LotQty(rem), n_fills, true));
                    }
                    SelfTradePrevention::CancelOldest => {
                        let _ = book.delete_order(maker.order_id)?;
                        continue;
                    }
                    SelfTradePrevention::CancelBoth => {
                        let _ = book.delete_order(maker.order_id)?;
                        return Ok((LotQty(filled), LotQty(rem), n_fills, true));
                    }
                    SelfTradePrevention::DecrementAndCancel => {
                        let dec = rem.min(maker_total);
                        let _ = book.cancel_order(maker.order_id, LotQty(dec))?;
                        rem -= dec;
                        stp_canceled += dec;
                        if rem == 0 {
                            return Ok((LotQty(filled), LotQty(stp_canceled), n_fills, true));
                        }
                        continue;
                    }
                }
            }

            if n_fills >= fills_out.len() {
                return Err(Error::invalid(
                    "matching.fills_out",
                    "fills_out slice capacity exhausted during match",
                ));
            }
            // Match against resting head's visible slice first so replenished icebergs lose priority!
            let step_cap = rem.min(maker.remaining_qty.0);
            let actual = book.execute_order(maker.order_id, LotQty(step_cap))?;
            fills_out[n_fills] = MatchFill {
                maker_order_id: maker.order_id,
                taker_order_id: order.order_id,
                price: best_px,
                qty: actual,
                aggressor_side: order.side,
            };
            n_fills += 1;
            rem -= actual.0;
            filled += actual.0;
        }

        Ok((LotQty(filled), LotQty(stp_canceled), n_fills, false))
    }

    fn match_pro_rata(
        &mut self,
        book: &mut L3SlabBook,
        order: &IncomingOrder,
        eff_limit: Option<PriceTicks>,
        top_min_qty: LotQty,
        pro_rata_min_alloc: LotQty,
        fills_out: &mut [MatchFill],
    ) -> Result<(LotQty, LotQty, usize, bool)> {
        let mut rem = order.qty.0;
        let mut filled = 0_i64;
        let mut n_fills = 0_usize;

        while rem > 0 {
            let Some((slot, best_px, head_idx)) = book.best_opposite_head_slot(order.side) else {
                break;
            };
            if !Self::prices_cross(order.side, eff_limit, best_px) || head_idx == NULL_SLAB_INDEX {
                break;
            }

            // Snapshot visible FIFO order list at `slot` into pre-allocated scratch (0 heap allocs)
            self.pro_rata_scratch.clear();
            let resting_side = order.side.opposite();
            let (mut cur, _) = book.level_head_and_visible(resting_side, slot);
            while cur != NULL_SLAB_INDEX
                && self.pro_rata_scratch.len() < self.pro_rata_scratch.capacity()
            {
                let node = book.node_at(cur);
                self.pro_rata_scratch.push(ProRataCandidate {
                    order_id: node.order_id,
                    account_id: node.account_id,
                    visible_qty: node.remaining_qty.0,
                    alloc_qty: 0,
                });
                cur = node.next_idx;
            }

            // Handle STP before computing level total
            if order.stp != SelfTradePrevention::None && order.account_id.0 != 0 {
                for cand in &mut self.pro_rata_scratch {
                    if cand.account_id == order.account_id {
                        match order.stp {
                            SelfTradePrevention::CancelNewest | SelfTradePrevention::CancelBoth => {
                                if order.stp == SelfTradePrevention::CancelBoth {
                                    let _ = book.delete_order(cand.order_id)?;
                                }
                                return Ok((LotQty(filled), LotQty(rem), n_fills, true));
                            }
                            SelfTradePrevention::CancelOldest
                            | SelfTradePrevention::DecrementAndCancel => {
                                let _ = book.delete_order(cand.order_id)?;
                                cand.visible_qty = 0;
                            }
                            SelfTradePrevention::None => {}
                        }
                    }
                }
            }

            let level_vis_total: i64 = self.pro_rata_scratch.iter().map(|c| c.visible_qty).sum();
            if level_vis_total <= 0 {
                continue;
            }

            let mut level_rem = rem.min(level_vis_total);

            // Phase A: Top-Order 100% Priority when head order meets `top_min_qty`
            if let Some(first) = self.pro_rata_scratch.first_mut()
                && first.visible_qty >= top_min_qty.0
                && top_min_qty.0 > 0
            {
                let top_take = level_rem.min(first.visible_qty);
                first.alloc_qty += top_take;
                level_rem -= top_take;
            }

            // Phase B: Exact integer floor Pro-Rata across remaining visible quantities
            let elig_total: i64 = self
                .pro_rata_scratch
                .iter()
                .map(|c| c.visible_qty - c.alloc_qty)
                .sum();
            if level_rem > 0 && elig_total > 0 {
                let to_distribute = level_rem;
                for cand in &mut self.pro_rata_scratch {
                    let avail = cand.visible_qty - cand.alloc_qty;
                    if avail <= 0 {
                        continue;
                    }
                    let share = ((i128::from(to_distribute) * i128::from(avail))
                        / i128::from(elig_total)) as i64;
                    if share >= pro_rata_min_alloc.0.max(1) {
                        let grant = share.min(avail).min(level_rem);
                        cand.alloc_qty += grant;
                        level_rem -= grant;
                    }
                }
            }

            // Phase C: Strict FIFO residual allocation (1 lot or remaining blocks from head to tail)
            if level_rem > 0 {
                for cand in &mut self.pro_rata_scratch {
                    if level_rem <= 0 {
                        break;
                    }
                    let avail = cand.visible_qty - cand.alloc_qty;
                    if avail > 0 {
                        let grant = avail.min(level_rem);
                        cand.alloc_qty += grant;
                        level_rem -= grant;
                    }
                }
            }

            // Commit fills to book
            for &cand in &self.pro_rata_scratch {
                if cand.alloc_qty <= 0 {
                    continue;
                }
                if n_fills >= fills_out.len() {
                    return Err(Error::invalid(
                        "matching.fills_out",
                        "fills_out slice capacity exhausted during Pro-Rata match",
                    ));
                }
                let actual = book.execute_order(cand.order_id, LotQty(cand.alloc_qty))?;
                fills_out[n_fills] = MatchFill {
                    maker_order_id: cand.order_id,
                    taker_order_id: order.order_id,
                    price: best_px,
                    qty: actual,
                    aggressor_side: order.side,
                };
                n_fills += 1;
                rem -= actual.0;
                filled += actual.0;
            }
        }

        Ok((LotQty(filled), LotQty::ZERO, n_fills, false))
    }
}

/// Order entered into an Opening or Closing [`solve_call_auction`] cross.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct AuctionOrder {
    /// Order identifier.
    pub order_id: VenueOrderId,
    /// Buy or Sell direction.
    pub side: Side,
    /// Limit price (`None` for Market-On-Open `MOO` / Market-On-Close `MOC` orders).
    pub limit_price: Option<PriceTicks>,
    /// Order quantity in lots (`> 0`).
    pub qty: LotQty,
}

/// Equilibrium clearing summary produced by [`solve_call_auction`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CallAuctionResult {
    /// Equilibrium clearing price maximizing matched volume.
    pub clearing_price: PriceTicks,
    /// Total executable matched volume in lots (`> 0`).
    pub matched_volume: LotQty,
    /// Signed order imbalance at `clearing_price` (`cum_buy - cum_sell`).
    pub signed_imbalance: LotQty,
}

/// Solves the Walrasian Opening / Closing Call Auction equilibrium clearing price:
/// 1. Maximizes executable `matched_volume = min(cum_buy(P), cum_sell(P))`;
/// 2. Minimizes absolute imbalance `|cum_buy(P) - cum_sell(P)|`;
/// 3. Minimizes distance `|P - reference_price|` to prior close / indicative mid.
///
/// Returns `None` if zero volume can cross at any candidate price.
#[must_use]
pub fn solve_call_auction(
    orders: &[AuctionOrder],
    reference_price: Option<PriceTicks>,
) -> Option<CallAuctionResult> {
    if orders.is_empty() {
        return None;
    }
    let mut candidates: Vec<PriceTicks> = orders.iter().filter_map(|o| o.limit_price).collect();
    if let Some(ref_px) = reference_price {
        candidates.push(ref_px);
    }
    candidates.sort_unstable();
    candidates.dedup();
    if candidates.is_empty() {
        return None;
    }

    let mut best: Option<CallAuctionResult> = None;
    for &px in &candidates {
        let mut cum_buy = 0_i64;
        let mut cum_sell = 0_i64;
        for o in orders {
            if o.qty.0 <= 0 {
                continue;
            }
            match (o.side, o.limit_price) {
                (Side::Buy, None) => cum_buy = cum_buy.saturating_add(o.qty.0),
                (Side::Buy, Some(lim)) if lim >= px => cum_buy = cum_buy.saturating_add(o.qty.0),
                (Side::Sell, None) => cum_sell = cum_sell.saturating_add(o.qty.0),
                (Side::Sell, Some(lim)) if lim <= px => {
                    cum_sell = cum_sell.saturating_add(o.qty.0);
                }
                _ => {}
            }
        }
        let matched = cum_buy.min(cum_sell);
        if matched <= 0 {
            continue;
        }
        let signed_imb = cum_buy.saturating_sub(cum_sell);
        let cand = CallAuctionResult {
            clearing_price: px,
            matched_volume: LotQty(matched),
            signed_imbalance: LotQty(signed_imb),
        };

        let take = match best {
            None => true,
            Some(cur) => {
                if cand.matched_volume > cur.matched_volume {
                    true
                } else if cand.matched_volume < cur.matched_volume {
                    false
                } else {
                    let cand_abs_imb = cand.signed_imbalance.0.saturating_abs();
                    let cur_abs_imb = cur.signed_imbalance.0.saturating_abs();
                    if cand_abs_imb < cur_abs_imb {
                        true
                    } else if cand_abs_imb > cur_abs_imb {
                        false
                    } else if let Some(r) = reference_price {
                        let cand_dist = (cand.clearing_price.0 - r.0).saturating_abs();
                        let cur_dist = (cur.clearing_price.0 - r.0).saturating_abs();
                        cand_dist < cur_dist
                    } else {
                        false
                    }
                }
            }
        };
        if take {
            best = Some(cand);
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use stratyx_core::{AccountId, LotQty, PriceTicks, Result, Side, SymbolId, VenueOrderId};

    use crate::events::{OrderFlags, SelfTradePrevention, TimeInForce};
    use crate::l3::{L3BookCapacity, L3SlabBook};
    use crate::matching::{
        AuctionOrder, IncomingOrder, MatchFill, MatchRejectReason, MatchingAlgorithm,
        MatchingEngine, PegMode, solve_call_auction,
    };

    fn make_order(
        id: u64,
        acct: u32,
        side: Side,
        px: Option<i64>,
        qty: i64,
        tif: TimeInForce,
    ) -> IncomingOrder {
        IncomingOrder {
            order_id: VenueOrderId(id),
            account_id: AccountId(acct),
            side,
            limit_price: px.map(PriceTicks),
            peg: None,
            qty: LotQty(qty),
            tif,
            flags: OrderFlags::default(),
            stp: SelfTradePrevention::None,
        }
    }

    #[test]
    fn fifo_matching_handles_post_only_fok_stp_and_midpoint_pegs() -> Result<()> {
        let sym = SymbolId::new("NVDA")?;
        let mut book = L3SlabBook::with_capacity(
            sym,
            L3BookCapacity {
                max_resting_orders: 64,
            },
        )?;
        let mut eng = MatchingEngine::with_capacity(MatchingAlgorithm::PriceTimeFifo, 32);
        let mut fills = [MatchFill::default(); 16];

        // Seed resting bid @ 100 (qty 50) and resting ask @ 104 (qty 80, acct 7)
        let _ = eng.process_order(
            &mut book,
            &make_order(1, 1, Side::Buy, Some(100), 50, TimeInForce::Gtc),
            &mut fills,
        )?;
        let _ = eng.process_order(
            &mut book,
            &make_order(2, 7, Side::Sell, Some(104), 80, TimeInForce::Gtc),
            &mut fills,
        )?;

        // Post-Only crossing order at 104 must reject cleanly without touching resting ask
        let mut po = make_order(3, 2, Side::Buy, Some(104), 20, TimeInForce::Gtc);
        po.flags.post_only = true;
        let out_po = eng.process_order(&mut book, &po, &mut fills)?;
        assert_eq!(
            out_po.reject_reason,
            Some(MatchRejectReason::PostOnlyWouldCross)
        );
        assert_eq!(book.best_ask().map(|l| l.total_qty), Some(LotQty(80)));

        // FOK for 100 lots (> 80 available) must reject atomically with 0 fills
        let fok = make_order(4, 2, Side::Buy, Some(104), 100, TimeInForce::Fok);
        let out_fok = eng.process_order(&mut book, &fok, &mut fills)?;
        assert_eq!(
            out_fok.reject_reason,
            Some(MatchRejectReason::FokInsufficientLiquidity)
        );
        assert_eq!(out_fok.filled_qty, LotQty::ZERO);

        // STP CancelNewest when same account (acct 7) crosses its own ask @ 104
        let mut stp_buy = make_order(5, 7, Side::Buy, Some(104), 30, TimeInForce::Ioc);
        stp_buy.stp = SelfTradePrevention::CancelNewest;
        let out_stp = eng.process_order(&mut book, &stp_buy, &mut fills)?;
        assert_eq!(out_stp.filled_qty, LotQty::ZERO);
        assert_eq!(
            out_stp.reject_reason,
            Some(MatchRejectReason::SelfTradePrevented)
        );

        // Midpoint peg buy rests at (100 + 104) / 2 = 102
        let mut peg_buy = make_order(6, 3, Side::Buy, None, 40, TimeInForce::Gtc);
        peg_buy.peg = Some(PegMode::MidpointPeg);
        let out_peg = eng.process_order(&mut book, &peg_buy, &mut fills)?;
        assert_eq!(out_peg.resting_qty, LotQty(40));
        assert_eq!(book.best_bid().map(|l| l.price), Some(PriceTicks(102)));
        Ok(())
    }

    #[test]
    fn cme_pro_rata_with_top_and_call_auction_match_exact_allocations() -> Result<()> {
        let sym = SymbolId::new("SR3Z6")?;
        let mut book = L3SlabBook::with_capacity(
            sym,
            L3BookCapacity {
                max_resting_orders: 64,
            },
        )?;
        let mut eng = MatchingEngine::with_capacity(
            MatchingAlgorithm::ProRataWithTop {
                top_min_qty: LotQty(50),
                pro_rata_min_alloc: LotQty(2),
            },
            32,
        );
        let mut fills = [MatchFill::default(); 16];

        // Resting asks at 9_500: Head #1 has 60 (>= top_min_qty 50!), #2 has 100, #3 has 300
        book.add_order(VenueOrderId(1), Side::Sell, PriceTicks(9_500), LotQty(60))?;
        book.add_order(VenueOrderId(2), Side::Sell, PriceTicks(9_500), LotQty(100))?;
        book.add_order(VenueOrderId(3), Side::Sell, PriceTicks(9_500), LotQty(300))?;

        // Incoming buy of 140 lots:
        // - Top order #1 gets 100% of its 60 lots first -> 80 remaining
        // - Remaining 80 split pro-rata 100:300 (1:3) across #2 (20 lots) and #3 (60 lots)!
        let taker = make_order(99, 9, Side::Buy, Some(9_500), 140, TimeInForce::Ioc);
        let out = eng.process_order(&mut book, &taker, &mut fills)?;
        assert_eq!(out.filled_qty, LotQty(140));
        assert_eq!(out.fill_count, 3);
        assert_eq!(
            (fills[0].maker_order_id, fills[0].qty),
            (VenueOrderId(1), LotQty(60))
        );
        assert_eq!(
            (fills[1].maker_order_id, fills[1].qty),
            (VenueOrderId(2), LotQty(20))
        );
        assert_eq!(
            (fills[2].maker_order_id, fills[2].qty),
            (VenueOrderId(3), LotQty(60))
        );

        // Walrasian Opening Call Auction test
        let auction_orders = [
            AuctionOrder {
                order_id: VenueOrderId(1),
                side: Side::Buy,
                limit_price: None, // MOO 100
                qty: LotQty(100),
            },
            AuctionOrder {
                order_id: VenueOrderId(2),
                side: Side::Buy,
                limit_price: Some(PriceTicks(10_010)),
                qty: LotQty(200),
            },
            AuctionOrder {
                order_id: VenueOrderId(3),
                side: Side::Sell,
                limit_price: Some(PriceTicks(10_000)),
                qty: LotQty(150),
            },
            AuctionOrder {
                order_id: VenueOrderId(4),
                side: Side::Sell,
                limit_price: Some(PriceTicks(10_005)),
                qty: LotQty(150),
            },
        ];
        // At 10_005: cum_buy = 300, cum_sell = 300 -> matched = 300, imbalance = 0!
        let res = solve_call_auction(&auction_orders, Some(PriceTicks(10_004)));
        assert!(res.is_some());
        if let Some(clear) = res {
            assert_eq!(clear.clearing_price, PriceTicks(10_005));
            assert_eq!(clear.matched_volume, LotQty(300));
            assert_eq!(clear.signed_imbalance, LotQty::ZERO);
        }
        Ok(())
    }
}
