//! Aggregated L2 order books (`L2Book` & zero-allocation flat [`L2PriceBook`]), Stoikov microprice,
//! depth slope/imbalance diagnostics, and fee/rebate-adjusted Multi-Venue [`ConsolidatedBook`].

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use stratyx_core::{
    Error, FeeSchedule, LiquidityRole, LotQty, PriceTicks, Result, Side, SymbolId, VenueId,
};

use crate::l3::{Bitmap65536, PRICE_RING_SLOTS};

const HALF_RING_TICKS: i64 = (PRICE_RING_SLOTS / 2) as i64;

/// Aggregated depth and order count at a single [`PriceTicks`] level.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct BookLevel {
    /// Price level in integer ticks.
    pub price: PriceTicks,
    /// Total visible resting quantity in lots.
    pub total_qty: LotQty,
    /// Number of distinct resting orders at this price (`0` when unknown on L2 feeds).
    pub order_count: u32,
}

/// Top-of-book (`BBO`) summary with mid-price, spread, imbalance, and microprice helpers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct TopOfBook {
    /// Best bid level.
    pub bid: BookLevel,
    /// Best ask level.
    pub ask: BookLevel,
}

impl TopOfBook {
    /// Quoted spread in integer ticks (`ask.price - bid.price`).
    #[must_use]
    pub const fn spread_ticks(&self) -> i64 {
        self.ask.price.0.saturating_sub(self.bid.price.0)
    }

    /// Arithmetic mid-price in floating-point tick units.
    #[must_use]
    pub fn mid_ticks(&self) -> f64 {
        0.5 * (self.bid.price.0 as f64 + self.ask.price.0 as f64)
    }

    /// Queue-depth imbalance $I \in [-1, 1]$ defined as $(Q_b - Q_a) / (Q_b + Q_a)$.
    #[must_use]
    pub fn queue_imbalance(&self) -> f64 {
        let qb = self.bid.total_qty.0 as f64;
        let qa = self.ask.total_qty.0 as f64;
        let denom = qb + qa;
        if denom <= 0.0 { 0.0 } else { (qb - qa) / denom }
    }

    /// Linear queue-weighted microprice $(Q_b P_a + Q_a P_b) / (Q_b + Q_a)$ in tick units.
    #[must_use]
    pub fn microprice_ticks(&self) -> f64 {
        let qb = self.bid.total_qty.0 as f64;
        let qa = self.ask.total_qty.0 as f64;
        let denom = qb + qa;
        if denom <= 0.0 {
            self.mid_ticks()
        } else {
            (qb * (self.ask.price.0 as f64) + qa * (self.bid.price.0 as f64)) / denom
        }
    }
}

/// General-purpose sparse price-ordered L2 limit order book (`BTreeMap`-backed).
#[derive(Debug, Clone)]
pub struct L2Book {
    symbol: SymbolId,
    bids: BTreeMap<PriceTicks, BookLevel>,
    asks: BTreeMap<PriceTicks, BookLevel>,
}

impl L2Book {
    /// Creates an empty [`L2Book`] for `symbol`.
    #[must_use]
    pub const fn new(symbol: SymbolId) -> Self {
        Self {
            symbol,
            bids: BTreeMap::new(),
            asks: BTreeMap::new(),
        }
    }

    /// Returns the instrument [`SymbolId`].
    #[must_use]
    pub const fn symbol(&self) -> SymbolId {
        self.symbol
    }

    /// Sets or removes (`total_qty <= 0`) an aggregated price level.
    pub fn set_level(
        &mut self,
        side: Side,
        price: PriceTicks,
        total_qty: LotQty,
        order_count: u32,
    ) {
        let map = match side {
            Side::Buy => &mut self.bids,
            Side::Sell => &mut self.asks,
        };
        if total_qty.0 <= 0 {
            map.remove(&price);
        } else {
            map.insert(
                price,
                BookLevel {
                    price,
                    total_qty,
                    order_count,
                },
            );
        }
    }

    /// Clears both bid and ask sides.
    pub fn clear(&mut self) {
        self.bids.clear();
        self.asks.clear();
    }

    /// Returns the current [`TopOfBook`] when both sides have at least one resting level.
    #[must_use]
    pub fn top_of_book(&self) -> Option<TopOfBook> {
        let (&_, &bid) = self.bids.iter().next_back()?;
        let (&_, &ask) = self.asks.iter().next()?;
        Some(TopOfBook { bid, ask })
    }
}

/// Zero-allocation flat ring-centered L2 order book (`BK02`) backed by [`Bitmap65536`].
///
/// Delivers $O(1)$ `set_level` and `top_of_book` updates with zero heap allocations after creation.
#[derive(Debug, Clone)]
pub struct L2PriceBook {
    symbol: SymbolId,
    base_price: Option<PriceTicks>,
    bids: Vec<BookLevel>,
    asks: Vec<BookLevel>,
    bid_bitmap: Bitmap65536,
    ask_bitmap: Bitmap65536,
}

impl L2PriceBook {
    /// Pre-allocates a `65,536`-tick flat [`L2PriceBook`] for `symbol`.
    #[must_use]
    pub fn new(symbol: SymbolId) -> Self {
        Self {
            symbol,
            base_price: None,
            bids: vec![BookLevel::default(); PRICE_RING_SLOTS],
            asks: vec![BookLevel::default(); PRICE_RING_SLOTS],
            bid_bitmap: Bitmap65536::new(),
            ask_bitmap: Bitmap65536::new(),
        }
    }

    /// Instrument [`SymbolId`].
    #[must_use]
    pub const fn symbol(&self) -> SymbolId {
        self.symbol
    }

    /// Clears all resting depth in place without freeing buffers.
    pub fn clear(&mut self) {
        self.bid_bitmap.clear_all();
        self.ask_bitmap.clear_all();
    }

    /// Updates or removes (`total_qty <= 0`) an L2 price level in $O(1)$ time (`0` allocations).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `price` falls outside the active `65,536`-tick ring window.
    pub fn set_level(
        &mut self,
        side: Side,
        price: PriceTicks,
        total_qty: LotQty,
        order_count: u32,
    ) -> Result<()> {
        let base = match self.base_price {
            Some(b) => b,
            None => {
                let b = PriceTicks(price.0.saturating_sub(HALF_RING_TICKS));
                self.base_price = Some(b);
                b
            }
        };
        let offset = price.0.saturating_sub(base.0);
        if !(0..(PRICE_RING_SLOTS as i64)).contains(&offset) {
            return Err(Error::invalid(
                "l2_price_book.price_range",
                "price lies outside active 65,536-tick window",
            ));
        }
        let slot = offset as usize;
        let (levels, bitmap) = match side {
            Side::Buy => (&mut self.bids, &mut self.bid_bitmap),
            Side::Sell => (&mut self.asks, &mut self.ask_bitmap),
        };
        if total_qty.0 <= 0 {
            levels[slot] = BookLevel::default();
            bitmap.clear(slot);
        } else {
            levels[slot] = BookLevel {
                price,
                total_qty,
                order_count,
            };
            bitmap.set(slot);
        }
        Ok(())
    }

    /// Current [`TopOfBook`] (`BBO`) in $O(1)$ time via bitmap bit-scans.
    #[inline]
    #[must_use]
    pub fn top_of_book(&self) -> Option<TopOfBook> {
        let bid_slot = self.bid_bitmap.max_occupied()?;
        let ask_slot = self.ask_bitmap.min_occupied()?;
        Some(TopOfBook {
            bid: self.bids[bid_slot],
            ask: self.asks[ask_slot],
        })
    }

    /// Writes up to `out.len()` best levels on `side` into `out` with zero heap allocations.
    pub fn depth_levels(&self, side: Side, out: &mut [BookLevel]) -> usize {
        let mut written = 0;
        match side {
            Side::Buy => {
                let mut cur = self.bid_bitmap.max_occupied();
                while let Some(slot) = cur {
                    if written >= out.len() {
                        break;
                    }
                    out[written] = self.bids[slot];
                    written += 1;
                    cur = self.bid_bitmap.prev_lower(slot);
                }
            }
            Side::Sell => {
                let mut cur = self.ask_bitmap.min_occupied();
                while let Some(slot) = cur {
                    if written >= out.len() {
                        break;
                    }
                    out[written] = self.asks[slot];
                    written += 1;
                    cur = self.ask_bitmap.next_higher(slot);
                }
            }
        }
        written
    }

    /// Exponentially decayed multi-level depth imbalance $\in [-1, 1]$ across top `max_levels`
    /// using level-rank weight $w_k = \text{decay}^k$ (`0 < decay <= 1`).
    #[must_use]
    pub fn multi_level_imbalance(&self, max_levels: usize, decay: f64) -> f64 {
        let cap = max_levels.clamp(1, 16);
        let r = decay.clamp(0.01, 1.0);
        let mut bid_buf = [BookLevel::default(); 16];
        let mut ask_buf = [BookLevel::default(); 16];
        let nb = self.depth_levels(Side::Buy, &mut bid_buf[..cap]);
        let na = self.depth_levels(Side::Sell, &mut ask_buf[..cap]);

        let mut w_bid = 0.0_f64;
        let mut weight = 1.0_f64;
        for lvl in &bid_buf[..nb] {
            w_bid += weight * (lvl.total_qty.0 as f64);
            weight *= r;
        }
        let mut w_ask = 0.0_f64;
        weight = 1.0_f64;
        for lvl in &ask_buf[..na] {
            w_ask += weight * (lvl.total_qty.0 as f64);
            weight *= r;
        }
        let denom = w_bid + w_ask;
        if denom <= 0.0 {
            0.0
        } else {
            (w_bid - w_ask) / denom
        }
    }
}

/// Venue-attributed BBO quote inside a [`ConsolidatedBook`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct VenueTopQuote {
    /// Venue identifier.
    pub venue: VenueId,
    /// Venue fee and rebate schedule.
    pub fees: FeeSchedule,
    /// Venue best bid (`None` if bid side empty).
    pub bid: Option<BookLevel>,
    /// Venue best ask (`None` if ask side empty).
    pub ask: Option<BookLevel>,
}

/// Net fee/rebate-adjusted best bid and best ask across fragmented execution venues (`BK02`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct NetConsolidatedNbbo {
    /// Venue offering highest net proceeds to an aggressive seller (`bid * (1 - taker_fee)`).
    pub best_bid_venue: VenueId,
    /// Raw quoted bid at `best_bid_venue`.
    pub raw_bid: BookLevel,
    /// All-in effective bid in tick units after taker fee or rebate.
    pub net_bid_ticks: f64,
    /// Venue offering lowest net cost to an aggressive buyer (`ask * (1 + taker_fee)`).
    pub best_ask_venue: VenueId,
    /// Raw quoted ask at `best_ask_venue`.
    pub raw_ask: BookLevel,
    /// All-in effective ask in tick units after taker fee or rebate.
    pub net_ask_ticks: f64,
}

impl NetConsolidatedNbbo {
    /// Returns `true` if `net_bid_ticks > net_ask_ticks` (instantaneous cross-venue net arbitrage).
    #[must_use]
    pub fn is_net_crossed(&self) -> bool {
        self.net_bid_ticks > self.net_ask_ticks
    }
}

/// Pre-allocated Multi-Venue Consolidated Book aggregating fragmented lit and inverted venues.
#[derive(Debug, Clone)]
pub struct ConsolidatedBook {
    symbol: SymbolId,
    venues: Vec<VenueTopQuote>,
}

impl ConsolidatedBook {
    /// Pre-allocates a [`ConsolidatedBook`] for `symbol` with capacity for `max_venues` feeds.
    #[must_use]
    pub fn with_max_venues(symbol: SymbolId, max_venues: usize) -> Self {
        Self {
            symbol,
            venues: Vec::with_capacity(max_venues.max(4)),
        }
    }

    /// Instrument [`SymbolId`].
    #[must_use]
    pub const fn symbol(&self) -> SymbolId {
        self.symbol
    }

    /// Upserts the top-of-book state for `quote.venue` (zero allocations once venues are registered).
    pub fn upsert_venue(&mut self, quote: VenueTopQuote) {
        for slot in &mut self.venues {
            if slot.venue == quote.venue {
                *slot = quote;
                return;
            }
        }
        self.venues.push(quote);
    }

    /// Computes raw Reg NMS-style National Best Bid and Best Offer (`NBBO`) aggregating sizes at touch.
    #[must_use]
    pub fn raw_nbbo(&self) -> Option<TopOfBook> {
        let mut best_bid: Option<BookLevel> = None;
        let mut best_ask: Option<BookLevel> = None;

        for v in &self.venues {
            if let Some(b) = v.bid
                && b.total_qty.0 > 0
            {
                match &mut best_bid {
                    None => best_bid = Some(b),
                    Some(cur) if b.price > cur.price => *cur = b,
                    Some(cur) if b.price == cur.price => {
                        cur.total_qty.0 = cur.total_qty.0.saturating_add(b.total_qty.0);
                        cur.order_count = cur.order_count.saturating_add(b.order_count);
                    }
                    Some(_) => {}
                }
            }
            if let Some(a) = v.ask
                && a.total_qty.0 > 0
            {
                match &mut best_ask {
                    None => best_ask = Some(a),
                    Some(cur) if a.price < cur.price => *cur = a,
                    Some(cur) if a.price == cur.price => {
                        cur.total_qty.0 = cur.total_qty.0.saturating_add(a.total_qty.0);
                        cur.order_count = cur.order_count.saturating_add(a.order_count);
                    }
                    Some(_) => {}
                }
            }
        }
        Some(TopOfBook {
            bid: best_bid?,
            ask: best_ask?,
        })
    }

    /// Computes fee- and taker-rebate-netted best executable venues across all active feeds.
    #[must_use]
    pub fn net_fee_nbbo(&self) -> Option<NetConsolidatedNbbo> {
        let mut best_bid: Option<(VenueId, BookLevel, f64)> = None;
        let mut best_ask: Option<(VenueId, BookLevel, f64)> = None;

        for v in &self.venues {
            let taker_rate = v.fees.rate_for(LiquidityRole::Taker);
            if let Some(b) = v.bid
                && b.total_qty.0 > 0
            {
                let net_b = (b.price.0 as f64) * (1.0 - taker_rate);
                let replace = match best_bid {
                    None => true,
                    Some((_, _, cur_net)) => net_b > cur_net,
                };
                if replace {
                    best_bid = Some((v.venue, b, net_b));
                }
            }
            if let Some(a) = v.ask
                && a.total_qty.0 > 0
            {
                let net_a = (a.price.0 as f64) * (1.0 + taker_rate);
                let replace = match best_ask {
                    None => true,
                    Some((_, _, cur_net)) => net_a < cur_net,
                };
                if replace {
                    best_ask = Some((v.venue, a, net_a));
                }
            }
        }

        let (best_bid_venue, raw_bid, net_bid_ticks) = best_bid?;
        let (best_ask_venue, raw_ask, net_ask_ticks) = best_ask?;
        Some(NetConsolidatedNbbo {
            best_bid_venue,
            raw_bid,
            net_bid_ticks,
            best_ask_venue,
            raw_ask,
            net_ask_ticks,
        })
    }
}

#[cfg(test)]
mod tests {
    use stratyx_core::{Bps, FeeSchedule, LotQty, PriceTicks, Result, Side, SymbolId, VenueId};

    use crate::l2::{BookLevel, ConsolidatedBook, L2PriceBook, VenueTopQuote};

    #[test]
    fn flat_l2_price_book_and_consolidated_net_nbbo_work_cleanly() -> Result<()> {
        let sym = SymbolId::new("SPY")?;
        let mut book = L2PriceBook::new(sym);
        book.set_level(Side::Buy, PriceTicks(50_000), LotQty(400), 8)?;
        book.set_level(Side::Buy, PriceTicks(49_999), LotQty(200), 4)?;
        book.set_level(Side::Sell, PriceTicks(50_001), LotQty(100), 2)?;

        let imb = book.multi_level_imbalance(3, 0.5);
        assert!(imb > 0.5);

        let mut cons = ConsolidatedBook::with_max_venues(sym, 4);
        cons.upsert_venue(VenueTopQuote {
            venue: VenueId(1),
            fees: FeeSchedule {
                maker_bps: Bps(-20),
                taker_bps: Bps(30),
            },
            bid: Some(BookLevel {
                price: PriceTicks(50_000),
                total_qty: LotQty(100),
                order_count: 1,
            }),
            ask: Some(BookLevel {
                price: PriceTicks(50_020),
                total_qty: LotQty(100),
                order_count: 1,
            }),
        });
        cons.upsert_venue(VenueTopQuote {
            venue: VenueId(2), // Inverted taker-rebate venue!
            fees: FeeSchedule {
                maker_bps: Bps(25),
                taker_bps: Bps(-15),
            },
            bid: Some(BookLevel {
                price: PriceTicks(50_000),
                total_qty: LotQty(150),
                order_count: 2,
            }),
            ask: Some(BookLevel {
                price: PriceTicks(50_020),
                total_qty: LotQty(150),
                order_count: 2,
            }),
        });

        let raw = cons.raw_nbbo();
        assert_eq!(raw.map(|t| t.bid.total_qty), Some(LotQty(250)));

        let net = cons.net_fee_nbbo();
        assert!(net.is_some());
        if let Some(nbbo) = net {
            assert_eq!(nbbo.best_bid_venue, VenueId(2));
            assert_eq!(nbbo.best_ask_venue, VenueId(2));
            assert!(!nbbo.is_net_crossed());
        }
        Ok(())
    }
}
