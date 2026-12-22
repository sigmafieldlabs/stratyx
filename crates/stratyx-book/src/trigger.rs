//! Exchange contingent & stop-trigger book (`StopMarket`, `StopLimit`, `TrailingStop`,
//! `MarketIfTouched (MIT)`, `LimitIfTouched (LIT)`) and `Good-Til-Date (GTD)` nanosecond deadline
//! expiration sweeper (`U1`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use stratyx_core::{AccountId, Error, LotQty, PriceTicks, Result, Side, UnixNanos, VenueOrderId};

use crate::events::{OrderFlags, SelfTradePrevention, TimeInForce};
use crate::l3::L3SlabBook;
use crate::matching::{IncomingOrder, MatchFill, MatchOutcome, MatchingEngine};

/// Trigger rule governing when a parked contingent order activates into [`MatchingEngine`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum TriggerCondition {
    /// Triggers an unpriced `Market` sweep on adverse breakout (`Buy >= stop`, `Sell <= stop`).
    StopMarket {
        /// Breakout stop trigger price.
        stop_price: PriceTicks,
    },
    /// Triggers a `Limit` order capped at `limit_price` on adverse breakout (`Buy >= stop`, `Sell <= stop`).
    StopLimit {
        /// Breakout stop trigger price.
        stop_price: PriceTicks,
        /// Limit price once elected.
        limit_price: PriceTicks,
    },
    /// Dynamic ratcheting trailing stop tracking extreme favorable price excursions.
    TrailingStop {
        /// Positive trailing distance in integer ticks (`>= 1`).
        trail_offset_ticks: i64,
        /// Optional limit-price offset relative to triggered stop (`None` = trailing stop-market).
        limit_offset_ticks: Option<i64>,
    },
    /// Triggers a `Market` order on favorable mean-reverting touch (`Buy <= touch`, `Sell >= touch`).
    MarketIfTouched {
        /// Favorable touch trigger price.
        touch_price: PriceTicks,
    },
    /// Triggers a `Limit` order on favorable touch (`Buy <= touch`, `Sell >= touch`).
    LimitIfTouched {
        /// Favorable touch trigger price.
        touch_price: PriceTicks,
        /// Limit price once elected.
        limit_price: PriceTicks,
    },
}

/// Parked contingent order awaiting price election or `GTD` expiration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ContingentOrder {
    /// Venue-assigned unique order ID.
    pub order_id: VenueOrderId,
    /// Beneficial account for STP.
    pub account_id: AccountId,
    /// Buy or Sell direction.
    pub side: Side,
    /// Order quantity in lots (`> 0`).
    pub qty: LotQty,
    /// Trigger condition (`Stop`, `TrailingStop`, `MIT`, `LIT`).
    pub condition: TriggerCondition,
    /// Time-in-force once elected (and optional `Gtd` expiry while parked).
    pub tif: TimeInForce,
    /// Execution flags once elected.
    pub flags: OrderFlags,
    /// Self-trade prevention policy.
    pub stp: SelfTradePrevention,
}

#[derive(Debug, Clone, Copy)]
struct ParkedTriggerEntry {
    seq: u64,
    order: ContingentOrder,
    extreme_watermark: PriceTicks,
    effective_stop: PriceTicks,
}

/// Elected trigger execution record emitted by [`ContingentOrderBook::on_reference_price`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TriggerActivation {
    /// Elected order identifier.
    pub order_id: VenueOrderId,
    /// Reference price at which election occurred.
    pub elected_at_price: PriceTicks,
    /// Matching engine outcome.
    pub outcome: MatchOutcome,
    /// Executed fills generated upon election.
    pub fills: Vec<MatchFill>,
}

/// Deterministic contingent stop/trailing/touch order manager and `GTD` deadline sweeper.
#[derive(Debug, Clone, Default)]
pub struct ContingentOrderBook {
    next_seq: u64,
    parked: Vec<ParkedTriggerEntry>,
    gtd_resting: BTreeMap<VenueOrderId, u64>,
}

impl ContingentOrderBook {
    /// Creates an empty [`ContingentOrderBook`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of currently parked (unelected) contingent orders.
    #[must_use]
    pub fn parked_count(&self) -> usize {
        self.parked.len()
    }

    /// Registers a resting lit [`TimeInForce::Gtd`] order on `L3SlabBook` so [`Self::sweep_expired_gtd`]
    /// automatically removes it once `now_ns >= expire_ns`.
    pub fn track_resting_gtd(&mut self, order_id: VenueOrderId, tif: TimeInForce) {
        if let TimeInForce::Gtd { expire_ns } = tif {
            self.gtd_resting.insert(order_id, expire_ns);
        }
    }

    /// Parks a validated [`ContingentOrder`] anchored at `current_ref_price`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `qty <= 0`, `trail_offset_ticks <= 0`, or `order_id` duplicates.
    pub fn submit_contingent(
        &mut self,
        order: ContingentOrder,
        current_ref_price: PriceTicks,
    ) -> Result<()> {
        if order.qty.0 <= 0 {
            return Err(Error::invalid("contingent.qty", "qty must be > 0"));
        }
        if self
            .parked
            .iter()
            .any(|e| e.order.order_id == order.order_id)
        {
            return Err(Error::invalid(
                "contingent.order_id",
                "duplicate contingent VenueOrderId",
            ));
        }
        let effective_stop = match order.condition {
            TriggerCondition::StopMarket { stop_price }
            | TriggerCondition::StopLimit { stop_price, .. } => stop_price,
            TriggerCondition::MarketIfTouched { touch_price }
            | TriggerCondition::LimitIfTouched { touch_price, .. } => touch_price,
            TriggerCondition::TrailingStop {
                trail_offset_ticks, ..
            } => {
                if trail_offset_ticks <= 0 || current_ref_price.0 <= 0 {
                    return Err(Error::invalid(
                        "contingent.trailing_stop",
                        "trail_offset_ticks and current_ref_price must be > 0",
                    ));
                }
                match order.side {
                    Side::Sell => PriceTicks((current_ref_price.0 - trail_offset_ticks).max(1)),
                    Side::Buy => PriceTicks(current_ref_price.0 + trail_offset_ticks),
                }
            }
        };
        let seq = self.next_seq;
        self.next_seq = self.next_seq.saturating_add(1);
        self.parked.push(ParkedTriggerEntry {
            seq,
            order,
            extreme_watermark: current_ref_price,
            effective_stop,
        });
        Ok(())
    }

    /// Cancels a parked contingent order by `order_id`, returning `true` if removed.
    pub fn cancel_contingent(&mut self, order_id: VenueOrderId) -> bool {
        if let Some(pos) = self
            .parked
            .iter()
            .position(|e| e.order.order_id == order_id)
        {
            let _ = self.parked.remove(pos);
            true
        } else {
            false
        }
    }

    /// Sweeps and cancels all parked contingent orders and tracked `L3SlabBook` resting orders
    /// whose [`TimeInForce::Gtd`] `expire_ns <= now_ns`, returning all expired [`VenueOrderId`]s.
    pub fn sweep_expired_gtd(
        &mut self,
        now_ns: UnixNanos,
        book: &mut L3SlabBook,
    ) -> Vec<VenueOrderId> {
        let mut expired = Vec::new();
        self.parked.retain(|entry| match entry.order.tif {
            TimeInForce::Gtd { expire_ns } if expire_ns <= now_ns.0 => {
                expired.push(entry.order.order_id);
                false
            }
            _ => true,
        });

        let due_lit: Vec<VenueOrderId> = self
            .gtd_resting
            .iter()
            .filter_map(|(&oid, &exp)| if exp <= now_ns.0 { Some(oid) } else { None })
            .collect();
        for oid in due_lit {
            self.gtd_resting.remove(&oid);
            if book.cancel_order(oid, LotQty(i64::MAX)).is_ok() {
                expired.push(oid);
            }
        }
        expired
    }

    /// Updates trailing watermarks on `ref_price` (last trade or mark price), elects all triggered
    /// contingent orders in strict FIFO submission sequence, and cascades any resulting trade prints!
    ///
    /// # Errors
    ///
    /// Propagates [`MatchingEngine::process_order`] errors.
    pub fn on_reference_price(
        &mut self,
        initial_ref_price: PriceTicks,
        now_ns: UnixNanos,
        book: &mut L3SlabBook,
        matcher: &mut MatchingEngine,
    ) -> Result<Vec<TriggerActivation>> {
        let _ = self.sweep_expired_gtd(now_ns, book);
        let mut activations = Vec::new();
        let mut current_px = initial_ref_price;

        for _cascade_round in 0..16 {
            // 1. Ratchet trailing-stop watermarks on current_px
            for entry in &mut self.parked {
                if let TriggerCondition::TrailingStop {
                    trail_offset_ticks, ..
                } = entry.order.condition
                {
                    match entry.order.side {
                        Side::Sell if current_px > entry.extreme_watermark => {
                            entry.extreme_watermark = current_px;
                            entry.effective_stop =
                                PriceTicks((current_px.0 - trail_offset_ticks).max(1));
                        }
                        Side::Buy if current_px < entry.extreme_watermark => {
                            entry.extreme_watermark = current_px;
                            entry.effective_stop = PriceTicks(current_px.0 + trail_offset_ticks);
                        }
                        _ => {}
                    }
                }
            }

            // 2. Partition elected vs remaining in strict submission FIFO order
            self.parked.sort_by_key(|e| e.seq);
            let mut elected = Vec::new();
            let mut kept = Vec::with_capacity(self.parked.len());
            for entry in self.parked.drain(..) {
                if is_elected(&entry, current_px) {
                    elected.push(entry);
                } else {
                    kept.push(entry);
                }
            }
            self.parked = kept;
            if elected.is_empty() {
                break;
            }

            let mut last_trade_px: Option<PriceTicks> = None;
            for entry in elected {
                let limit_px = resolved_elected_limit(&entry);
                let incoming = IncomingOrder {
                    order_id: entry.order.order_id,
                    account_id: entry.order.account_id,
                    side: entry.order.side,
                    limit_price: limit_px,
                    peg: None,
                    qty: entry.order.qty,
                    tif: entry.order.tif,
                    flags: entry.order.flags,
                    stp: entry.order.stp,
                };
                let mut fill_buf = [MatchFill::default(); 64];
                let outcome = matcher.process_order(book, &incoming, &mut fill_buf)?;
                if outcome.resting_qty.0 > 0 {
                    self.track_resting_gtd(incoming.order_id, incoming.tif);
                }
                let fills = fill_buf[..outcome.fill_count].to_vec();
                if let Some(last_fill) = fills.last() {
                    last_trade_px = Some(last_fill.price);
                }
                activations.push(TriggerActivation {
                    order_id: incoming.order_id,
                    elected_at_price: current_px,
                    outcome,
                    fills,
                });
            }

            match last_trade_px {
                Some(next_px) if next_px != current_px => current_px = next_px,
                _ => break,
            }
        }

        Ok(activations)
    }
}

const fn is_elected(entry: &ParkedTriggerEntry, ref_px: PriceTicks) -> bool {
    match entry.order.condition {
        TriggerCondition::StopMarket { stop_price }
        | TriggerCondition::StopLimit { stop_price, .. } => match entry.order.side {
            Side::Buy => ref_px.0 >= stop_price.0,
            Side::Sell => ref_px.0 <= stop_price.0,
        },
        TriggerCondition::TrailingStop { .. } => match entry.order.side {
            Side::Buy => ref_px.0 >= entry.effective_stop.0,
            Side::Sell => ref_px.0 <= entry.effective_stop.0,
        },
        TriggerCondition::MarketIfTouched { touch_price }
        | TriggerCondition::LimitIfTouched { touch_price, .. } => match entry.order.side {
            Side::Buy => ref_px.0 <= touch_price.0,
            Side::Sell => ref_px.0 >= touch_price.0,
        },
    }
}

fn resolved_elected_limit(entry: &ParkedTriggerEntry) -> Option<PriceTicks> {
    match entry.order.condition {
        TriggerCondition::StopMarket { .. } | TriggerCondition::MarketIfTouched { .. } => None,
        TriggerCondition::StopLimit { limit_price, .. }
        | TriggerCondition::LimitIfTouched { limit_price, .. } => Some(limit_price),
        TriggerCondition::TrailingStop {
            limit_offset_ticks: Some(off),
            ..
        } => match entry.order.side {
            Side::Buy => Some(PriceTicks(entry.effective_stop.0.saturating_add(off))),
            Side::Sell => Some(PriceTicks((entry.effective_stop.0 - off).max(1))),
        },
        TriggerCondition::TrailingStop {
            limit_offset_ticks: None,
            ..
        } => None,
    }
}

#[cfg(test)]
mod tests {
    use stratyx_core::{
        AccountId, LotQty, PriceTicks, Result, Side, SymbolId, UnixNanos, VenueOrderId,
    };

    use crate::{
        ContingentOrder, ContingentOrderBook, IncomingOrder, L3BookCapacity, L3SlabBook, MatchFill,
        MatchingAlgorithm, MatchingEngine, OrderFlags, SelfTradePrevention, TimeInForce,
        TriggerCondition,
    };

    #[test]
    fn post_only_slide_trailing_stops_mit_and_gtd_expiry_execute_deterministically() -> Result<()> {
        let sym = SymbolId::new("AAPL")?;
        let mut book = L3SlabBook::with_capacity(
            sym,
            L3BookCapacity {
                max_resting_orders: 128,
            },
        )?;
        let mut matcher = MatchingEngine::with_capacity(MatchingAlgorithm::PriceTimeFifo, 32);
        let mut triggers = ContingentOrderBook::new();
        let mut fills = [MatchFill::default(); 16];

        // Seed book: Bid 9_990 (100), Ask 10_000 (100)
        book.add_order(VenueOrderId(1), Side::Buy, PriceTicks(9_990), LotQty(100))?;
        book.add_order(VenueOrderId(2), Side::Sell, PriceTicks(10_000), LotQty(100))?;

        // 1. PostOnlySlide Buy @ 10_005 (crosses 10_000 ask!) slides passively to 9_999 instead of rejecting!
        let slide_buy = IncomingOrder {
            order_id: VenueOrderId(10),
            account_id: AccountId(1),
            side: Side::Buy,
            limit_price: Some(PriceTicks(10_005)),
            peg: None,
            qty: LotQty(25),
            tif: TimeInForce::Gtd { expire_ns: 500 },
            flags: OrderFlags {
                post_only: true,
                post_only_slide: true,
                display_qty: None,
            },
            stp: SelfTradePrevention::None,
        };
        let out_slide = matcher.process_order(&mut book, &slide_buy, &mut fills)?;
        assert_eq!(out_slide.resting_qty, LotQty(25));
        assert_eq!(book.best_bid().map(|b| b.price), Some(PriceTicks(9_999)));
        triggers.track_resting_gtd(VenueOrderId(10), slide_buy.tif);

        // 2. GTD sweep at t=600 expires VenueOrderId(10), restoring best bid to 9_990!
        let exp = triggers.sweep_expired_gtd(UnixNanos(600), &mut book);
        assert_eq!(exp, vec![VenueOrderId(10)]);
        assert_eq!(book.best_bid().map(|b| b.price), Some(PriceTicks(9_990)));

        // 3. Sell TrailingStop (trail = 20 ticks) anchored at 10_000 -> initial stop 9_980
        triggers.submit_contingent(
            ContingentOrder {
                order_id: VenueOrderId(20),
                account_id: AccountId(2),
                side: Side::Sell,
                qty: LotQty(40),
                condition: TriggerCondition::TrailingStop {
                    trail_offset_ticks: 20,
                    limit_offset_ticks: None,
                },
                tif: TimeInForce::Ioc,
                flags: OrderFlags::default(),
                stp: SelfTradePrevention::None,
            },
            PriceTicks(10_000),
        )?;

        // Rally to 10_015 ratchets Sell TrailingStop up to 9_995 without electing!
        let act1 = triggers.on_reference_price(
            PriceTicks(10_015),
            UnixNanos(700),
            &mut book,
            &mut matcher,
        )?;
        assert!(act1.is_empty());

        // Pullback to 9_994 (<= 9_995 ratcheted stop!) elects the Sell TrailingStop, sweeping 40 lots @ 9_990!
        let act2 = triggers.on_reference_price(
            PriceTicks(9_994),
            UnixNanos(800),
            &mut book,
            &mut matcher,
        )?;
        assert_eq!(act2.len(), 1);
        assert_eq!(act2[0].outcome.filled_qty, LotQty(40));

        // 4. Buy Market-If-Touched (MIT) on dip <= 9_985
        triggers.submit_contingent(
            ContingentOrder {
                order_id: VenueOrderId(30),
                account_id: AccountId(3),
                side: Side::Buy,
                qty: LotQty(15),
                condition: TriggerCondition::MarketIfTouched {
                    touch_price: PriceTicks(9_985),
                },
                tif: TimeInForce::Ioc,
                flags: OrderFlags::default(),
                stp: SelfTradePrevention::None,
            },
            PriceTicks(9_994),
        )?;
        let act3 = triggers.on_reference_price(
            PriceTicks(9_985),
            UnixNanos(900),
            &mut book,
            &mut matcher,
        )?;
        assert_eq!(act3.len(), 1);
        assert_eq!(act3[0].outcome.filled_qty, LotQty(15));
        Ok(())
    }
}
