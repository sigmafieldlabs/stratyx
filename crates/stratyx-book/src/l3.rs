//! Zero-allocation $O(1)$ L3 limit order book (`BK01`) backed by a pre-allocated [`L3OrderNode`]
//! slab arena, open-addressed Fibonacci-hashed order-ID table with backward-shift deletion, and a
//! 3-level hierarchical bitmap index spanning `65,536` contiguous price ticks.

use serde::{Deserialize, Serialize};
use stratyx_core::{AccountId, Error, LotQty, PriceTicks, Result, Side, SymbolId, VenueOrderId};

use crate::events::BookEvent;
use crate::l2::{BookLevel, TopOfBook};

/// Sentinel `u32` slab index denoting a null intrusive pointer (`u32::MAX`).
pub const NULL_SLAB_INDEX: u32 = u32::MAX;

/// Number of contiguous price-tick slots indexed by [`Bitmap65536`] (`16 * 64 * 64 = 65,536`).
pub const PRICE_RING_SLOTS: usize = 65_536;

const HALF_RING_TICKS: i64 = (PRICE_RING_SLOTS / 2) as i64;
const FIBONACCI_HASH_MULT: u64 = 0x9E37_79B9_7F4A_7C15;

/// Pre-allocation sizing parameters for [`L3SlabBook`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct L3BookCapacity {
    /// Maximum concurrent resting orders pre-allocated in the slab arena (`>= 16`).
    pub max_resting_orders: usize,
}

impl Default for L3BookCapacity {
    fn default() -> Self {
        Self {
            max_resting_orders: 65_536,
        }
    }
}

/// Cache-friendly L3 order node stored inside a contiguous pre-allocated slab (`0` heap pointers).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct L3OrderNode {
    /// Venue-assigned unique order identifier.
    pub order_id: VenueOrderId,
    /// Optional owning account identifier used by Self-Trade Prevention (`STP`).
    pub account_id: AccountId,
    /// Limit price in integer ticks.
    pub price: PriceTicks,
    /// Visible remaining open quantity in lots.
    pub remaining_qty: LotQty,
    /// Hidden iceberg reserve quantity in lots (`0` for lit orders).
    pub hidden_qty: LotQty,
    /// Replenishment peak size when visible quantity reaches zero (`0` for lit orders).
    pub display_peak: LotQty,
    /// Previous older order in the price-level FIFO queue (`NULL_SLAB_INDEX` at head).
    pub prev_idx: u32,
    /// Next newer order in the price-level FIFO queue (`NULL_SLAB_INDEX` at tail).
    pub next_idx: u32,
    /// Indexed slot inside the `65,536`-tick price array (or next-free slab link when free).
    pub slot_or_next_free: u32,
    /// Order side (`Buy` or `Sell`).
    pub side: Side,
}

/// Hierarchical `16 x 64 x 64` occupancy bitmap enabling $O(1)$ Best-Bid / Best-Ask bit scans
/// across `65,536` contiguous price ticks without loops or heap allocations.
#[derive(Debug, Clone)]
pub struct Bitmap65536 {
    l0: u16,
    l1: [u64; 16],
    l2: Vec<u64>,
}

impl Default for Bitmap65536 {
    fn default() -> Self {
        Self::new()
    }
}

impl Bitmap65536 {
    /// Allocates a zeroed `65,536`-bit hierarchical occupancy index (`8 KiB` L2 buffer).
    #[must_use]
    pub fn new() -> Self {
        Self {
            l0: 0,
            l1: [0_u64; 16],
            l2: vec![0_u64; 1_024],
        }
    }

    /// Clears all occupancy bits in $O(1)$ when empty or bounded fixed scan.
    pub fn clear_all(&mut self) {
        if self.l0 == 0 {
            return;
        }
        self.l0 = 0;
        self.l1 = [0_u64; 16];
        self.l2.fill(0);
    }

    /// Marks `slot` (`0..65_536`) as occupied in 3 bitwise OR operations.
    #[inline]
    pub fn set(&mut self, slot: usize) {
        if slot >= PRICE_RING_SLOTS {
            return;
        }
        let w2 = slot >> 6;
        let b2 = slot & 63;
        let w1 = w2 >> 6;
        let b1 = w2 & 63;
        self.l2[w2] |= 1_u64 << b2;
        self.l1[w1] |= 1_u64 << b1;
        self.l0 |= 1_u16 << w1;
    }

    /// Clears `slot` (`0..65_536`) and cascades upward when 64-bit words become empty.
    #[inline]
    pub fn clear(&mut self, slot: usize) {
        if slot >= PRICE_RING_SLOTS {
            return;
        }
        let w2 = slot >> 6;
        let b2 = slot & 63;
        let next_w2 = self.l2[w2] & !(1_u64 << b2);
        self.l2[w2] = next_w2;
        if next_w2 == 0 {
            let w1 = w2 >> 6;
            let b1 = w2 & 63;
            let next_w1 = self.l1[w1] & !(1_u64 << b1);
            self.l1[w1] = next_w1;
            if next_w1 == 0 {
                self.l0 &= !(1_u16 << w1);
            }
        }
    }

    /// Lowest occupied slot index (`Best Ask`) in $O(1)$ via three `trailing_zeros` instructions.
    #[inline]
    #[must_use]
    pub fn min_occupied(&self) -> Option<usize> {
        if self.l0 == 0 {
            return None;
        }
        let w1 = self.l0.trailing_zeros() as usize;
        let b1 = self.l1[w1].trailing_zeros() as usize;
        let w2 = (w1 << 6) | b1;
        let b2 = self.l2[w2].trailing_zeros() as usize;
        Some((w2 << 6) | b2)
    }

    /// Highest occupied slot index (`Best Bid`) in $O(1)$ via three `leading_zeros` instructions.
    #[inline]
    #[must_use]
    pub fn max_occupied(&self) -> Option<usize> {
        if self.l0 == 0 {
            return None;
        }
        let w1 = 15 - (self.l0.leading_zeros() as usize);
        let b1 = 63 - (self.l1[w1].leading_zeros() as usize);
        let w2 = (w1 << 6) | b1;
        let b2 = 63 - (self.l2[w2].leading_zeros() as usize);
        Some((w2 << 6) | b2)
    }

    /// Lowest occupied slot strictly greater than `slot` (ascending ask depth walk).
    #[must_use]
    pub fn next_higher(&self, slot: usize) -> Option<usize> {
        let start = slot.saturating_add(1);
        if start >= PRICE_RING_SLOTS || self.l0 == 0 {
            return None;
        }
        let w2 = start >> 6;
        let b2 = start & 63;
        let masked_l2 = self.l2[w2] & (!0_u64 << b2);
        if masked_l2 != 0 {
            return Some((w2 << 6) | (masked_l2.trailing_zeros() as usize));
        }
        let w1 = w2 >> 6;
        let b1 = (w2 & 63) + 1;
        if b1 < 64 {
            let masked_l1 = self.l1[w1] & (!0_u64 << b1);
            if masked_l1 != 0 {
                let nw2 = (w1 << 6) | (masked_l1.trailing_zeros() as usize);
                return Some((nw2 << 6) | (self.l2[nw2].trailing_zeros() as usize));
            }
        }
        let next_w1 = w1 + 1;
        if next_w1 < 16 {
            let masked_l0 = self.l0 & (!0_u16 << next_w1);
            if masked_l0 != 0 {
                let fw1 = masked_l0.trailing_zeros() as usize;
                let fb1 = self.l1[fw1].trailing_zeros() as usize;
                let fw2 = (fw1 << 6) | fb1;
                return Some((fw2 << 6) | (self.l2[fw2].trailing_zeros() as usize));
            }
        }
        None
    }

    /// Highest occupied slot strictly less than `slot` (descending bid depth walk).
    #[must_use]
    pub fn prev_lower(&self, slot: usize) -> Option<usize> {
        if slot == 0 || self.l0 == 0 {
            return None;
        }
        let target = slot - 1;
        let w2 = target >> 6;
        let b2 = target & 63;
        let mask2 = if b2 == 63 {
            !0_u64
        } else {
            (1_u64 << (b2 + 1)) - 1
        };
        let masked_l2 = self.l2[w2] & mask2;
        if masked_l2 != 0 {
            return Some((w2 << 6) | (63 - (masked_l2.leading_zeros() as usize)));
        }
        let w1 = w2 >> 6;
        let b1 = w2 & 63;
        if b1 > 0 {
            let masked_l1 = self.l1[w1] & ((1_u64 << b1) - 1);
            if masked_l1 != 0 {
                let pw2 = (w1 << 6) | (63 - (masked_l1.leading_zeros() as usize));
                return Some((pw2 << 6) | (63 - (self.l2[pw2].leading_zeros() as usize)));
            }
        }
        if w1 > 0 {
            let masked_l0 = self.l0 & ((1_u16 << w1) - 1);
            if masked_l0 != 0 {
                let fw1 = 15 - (masked_l0.leading_zeros() as usize);
                let fb1 = 63 - (self.l1[fw1].leading_zeros() as usize);
                let fw2 = (fw1 << 6) | fb1;
                return Some((fw2 << 6) | (63 - (self.l2[fw2].leading_zeros() as usize)));
            }
        }
        None
    }
}

#[derive(Debug, Clone, Copy)]
struct MapSlot {
    key: u64,
    slab_idx: u32,
    occupied: bool,
}

/// Allocation-free open-addressed Fibonacci hash table with backward-shift deletion.
///
/// Backward-shift deletion restores linear-probe chains without leaving tombstones, guaranteeing
/// bounded $O(1)$ lookup across arbitrarily long sessions with zero rehashing or heap allocations.
#[derive(Debug, Clone)]
struct OrderIdMap {
    slots: Vec<MapSlot>,
    mask: usize,
    shift: u32,
    len: usize,
}

impl OrderIdMap {
    fn with_max_entries(max_entries: usize) -> Self {
        // Load factor <= 0.50 via next power of two >= 2 * max_entries (minimum 32 slots).
        let desired = max_entries.saturating_mul(2).max(32);
        let cap = desired.next_power_of_two();
        let bits = cap.trailing_zeros();
        Self {
            slots: vec![
                MapSlot {
                    key: 0,
                    slab_idx: NULL_SLAB_INDEX,
                    occupied: false,
                };
                cap
            ],
            mask: cap - 1,
            shift: 64 - bits,
            len: 0,
        }
    }

    #[inline]
    fn ideal_bucket(&self, key: u64) -> usize {
        (key.wrapping_mul(FIBONACCI_HASH_MULT) >> self.shift) as usize
    }

    #[inline]
    fn get(&self, order_id: VenueOrderId) -> Option<u32> {
        let key = order_id.0;
        let mut idx = self.ideal_bucket(key);
        loop {
            let slot = self.slots[idx];
            if !slot.occupied {
                return None;
            }
            if slot.key == key {
                return Some(slot.slab_idx);
            }
            idx = (idx + 1) & self.mask;
        }
    }

    #[inline]
    fn insert(&mut self, order_id: VenueOrderId, slab_idx: u32) -> Result<()> {
        if self.len.saturating_mul(4) >= self.slots.len().saturating_mul(3) {
            return Err(Error::invalid(
                "l3_book.order_map",
                "order ID table reached 75% load capacity",
            ));
        }
        let key = order_id.0;
        let mut idx = self.ideal_bucket(key);
        loop {
            let slot = &mut self.slots[idx];
            if !slot.occupied {
                slot.key = key;
                slot.slab_idx = slab_idx;
                slot.occupied = true;
                self.len += 1;
                return Ok(());
            }
            if slot.key == key {
                return Err(Error::invalid(
                    "l3_book.order_id",
                    "duplicate active VenueOrderId inserted into L3SlabBook",
                ));
            }
            idx = (idx + 1) & self.mask;
        }
    }

    #[inline]
    fn remove(&mut self, order_id: VenueOrderId) -> Option<u32> {
        let key = order_id.0;
        let mut idx = self.ideal_bucket(key);
        loop {
            let slot = self.slots[idx];
            if !slot.occupied {
                return None;
            }
            if slot.key == key {
                let removed = slot.slab_idx;
                self.len = self.len.saturating_sub(1);
                self.backward_shift_delete(idx);
                return Some(removed);
            }
            idx = (idx + 1) & self.mask;
        }
    }

    #[inline]
    fn backward_shift_delete(&mut self, mut hole: usize) {
        let mut curr = (hole + 1) & self.mask;
        loop {
            let candidate = self.slots[curr];
            if !candidate.occupied {
                self.slots[hole].occupied = false;
                self.slots[hole].slab_idx = NULL_SLAB_INDEX;
                return;
            }
            let ideal = self.ideal_bucket(candidate.key);
            // Move `curr` back into `hole` if `ideal` does not lie cyclically in `(hole, curr]`.
            let dist_curr = curr.wrapping_sub(ideal) & self.mask;
            let dist_hole = hole.wrapping_sub(ideal) & self.mask;
            if dist_hole < dist_curr {
                self.slots[hole] = candidate;
                hole = curr;
            }
            curr = (curr + 1) & self.mask;
        }
    }

    fn clear(&mut self) {
        if self.len == 0 {
            return;
        }
        for s in &mut self.slots {
            s.occupied = false;
            s.slab_idx = NULL_SLAB_INDEX;
        }
        self.len = 0;
    }
}

#[derive(Debug, Clone, Copy)]
struct LevelFifoQueue {
    head_idx: u32,
    tail_idx: u32,
    visible_qty: LotQty,
    order_count: u32,
}

impl Default for LevelFifoQueue {
    fn default() -> Self {
        Self {
            head_idx: NULL_SLAB_INDEX,
            tail_idx: NULL_SLAB_INDEX,
            visible_qty: LotQty::ZERO,
            order_count: 0,
        }
    }
}

/// Zero-allocation $O(1)$ Level-3 intrusive FIFO order book (`BK01`).
///
/// Once constructed via [`L3SlabBook::with_capacity`], all `add_order`, `cancel_order`,
/// `modify_order`, `execute_order`, `top_of_book`, and `depth_levels` operations perform **zero
/// heap allocations**.
#[derive(Debug, Clone)]
pub struct L3SlabBook {
    symbol: SymbolId,
    base_price: Option<PriceTicks>,
    slab: Vec<L3OrderNode>,
    free_head: u32,
    active_orders: usize,
    id_map: OrderIdMap,
    bid_levels: Vec<LevelFifoQueue>,
    ask_levels: Vec<LevelFifoQueue>,
    bid_bitmap: Bitmap65536,
    ask_bitmap: Bitmap65536,
}

impl L3SlabBook {
    /// Pre-allocates an [`L3SlabBook`] for `symbol` with `capacity` order slots.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `max_resting_orders < 16` or exceeds `u32::MAX - 1`.
    pub fn with_capacity(symbol: SymbolId, capacity: L3BookCapacity) -> Result<Self> {
        let cap = capacity.max_resting_orders;
        if !(16..=(u32::MAX as usize - 1)).contains(&cap) {
            return Err(Error::invalid(
                "l3_book.max_resting_orders",
                "must lie between 16 and u32::MAX - 1",
            ));
        }
        let mut slab = Vec::with_capacity(cap);
        for idx in 0..cap {
            let next_free = if idx + 1 < cap {
                (idx + 1) as u32
            } else {
                NULL_SLAB_INDEX
            };
            slab.push(L3OrderNode {
                order_id: VenueOrderId(0),
                account_id: AccountId(0),
                price: PriceTicks::ZERO,
                remaining_qty: LotQty::ZERO,
                hidden_qty: LotQty::ZERO,
                display_peak: LotQty::ZERO,
                prev_idx: NULL_SLAB_INDEX,
                next_idx: NULL_SLAB_INDEX,
                slot_or_next_free: next_free,
                side: Side::Buy,
            });
        }
        Ok(Self {
            symbol,
            base_price: None,
            slab,
            free_head: 0,
            active_orders: 0,
            id_map: OrderIdMap::with_max_entries(cap),
            bid_levels: vec![LevelFifoQueue::default(); PRICE_RING_SLOTS],
            ask_levels: vec![LevelFifoQueue::default(); PRICE_RING_SLOTS],
            bid_bitmap: Bitmap65536::new(),
            ask_bitmap: Bitmap65536::new(),
        })
    }

    /// Returns the book's [`SymbolId`].
    #[must_use]
    pub const fn symbol(&self) -> SymbolId {
        self.symbol
    }

    /// Number of currently active resting orders in the slab.
    #[must_use]
    pub const fn active_order_count(&self) -> usize {
        self.active_orders
    }

    /// Explicitly sets the anchor center price when the book is empty.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if resting orders are currently present.
    pub fn set_anchor_price(&mut self, anchor: PriceTicks) -> Result<()> {
        if self.active_orders > 0 {
            return Err(Error::invalid(
                "l3_book.anchor",
                "cannot re-anchor while orders rest on book",
            ));
        }
        self.base_price = Some(PriceTicks(anchor.0.saturating_sub(HALF_RING_TICKS)));
        Ok(())
    }

    /// Resets the book to empty in place, retaining all pre-allocated slab and bitmap buffers.
    pub fn clear(&mut self) {
        self.id_map.clear();
        self.bid_bitmap.clear_all();
        self.ask_bitmap.clear_all();
        self.bid_levels.fill(LevelFifoQueue::default());
        self.ask_levels.fill(LevelFifoQueue::default());
        let cap = self.slab.len();
        for (idx, node) in self.slab.iter_mut().enumerate() {
            node.slot_or_next_free = if idx + 1 < cap {
                (idx + 1) as u32
            } else {
                NULL_SLAB_INDEX
            };
            node.prev_idx = NULL_SLAB_INDEX;
            node.next_idx = NULL_SLAB_INDEX;
            node.remaining_qty = LotQty::ZERO;
            node.hidden_qty = LotQty::ZERO;
        }
        self.free_head = 0;
        self.active_orders = 0;
    }

    #[inline]
    fn resolve_slot(&mut self, price: PriceTicks) -> Result<usize> {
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
                "l3_book.price_range",
                "order price lies outside active 65,536-tick ring window",
            ));
        }
        Ok(offset as usize)
    }

    #[inline]
    fn slot_to_price(&self, slot: usize) -> PriceTicks {
        let base = self.base_price.unwrap_or(PriceTicks::ZERO);
        PriceTicks(base.0.saturating_add(slot as i64))
    }

    /// Inserts a lit resting order at the FIFO tail of `price` in $O(1)$ time (`0` allocations).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] on duplicate `order_id`, non-positive `qty`, slab exhaustion,
    /// or out-of-window price.
    pub fn add_order(
        &mut self,
        order_id: VenueOrderId,
        side: Side,
        price: PriceTicks,
        qty: LotQty,
    ) -> Result<()> {
        self.add_iceberg_order(order_id, AccountId(0), side, price, qty, None)
    }

    /// Inserts a lit or iceberg resting order with account attribution (`STP`-ready) in $O(1)$ time.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `total_qty <= 0`, `display_qty` is invalid, `order_id`
    /// already exists, or the pre-allocated slab is full.
    pub fn add_iceberg_order(
        &mut self,
        order_id: VenueOrderId,
        account_id: AccountId,
        side: Side,
        price: PriceTicks,
        total_qty: LotQty,
        display_qty: Option<LotQty>,
    ) -> Result<()> {
        if total_qty.0 <= 0 {
            return Err(Error::invalid("l3_book.qty", "order quantity must be > 0"));
        }
        let (vis_qty, hid_qty, peak) = match display_qty {
            None => (total_qty, LotQty::ZERO, LotQty::ZERO),
            Some(d) => {
                if d.0 <= 0 || d > total_qty {
                    return Err(Error::invalid(
                        "l3_book.display_qty",
                        "iceberg display_qty must satisfy 0 < display_qty <= total_qty",
                    ));
                }
                (d, LotQty(total_qty.0 - d.0), d)
            }
        };

        if self.free_head == NULL_SLAB_INDEX {
            return Err(Error::invalid(
                "l3_book.capacity",
                "L3SlabBook pre-allocated order slab is full",
            ));
        }
        let slot = self.resolve_slot(price)?;
        let slab_idx = self.free_head;
        self.id_map.insert(order_id, slab_idx)?;

        let next_free = self.slab[slab_idx as usize].slot_or_next_free;
        self.free_head = next_free;
        self.active_orders += 1;

        self.slab[slab_idx as usize] = L3OrderNode {
            order_id,
            account_id,
            price,
            remaining_qty: vis_qty,
            hidden_qty: hid_qty,
            display_peak: peak,
            prev_idx: NULL_SLAB_INDEX,
            next_idx: NULL_SLAB_INDEX,
            slot_or_next_free: slot as u32,
            side,
        };
        self.push_queue_tail(side, slot, slab_idx, vis_qty);
        Ok(())
    }

    #[inline]
    fn push_queue_tail(&mut self, side: Side, slot: usize, slab_idx: u32, vis_qty: LotQty) {
        let (levels, bitmap) = match side {
            Side::Buy => (&mut self.bid_levels, &mut self.bid_bitmap),
            Side::Sell => (&mut self.ask_levels, &mut self.ask_bitmap),
        };
        let level = &mut levels[slot];
        let old_tail = level.tail_idx;
        self.slab[slab_idx as usize].prev_idx = old_tail;
        self.slab[slab_idx as usize].next_idx = NULL_SLAB_INDEX;
        if old_tail == NULL_SLAB_INDEX {
            level.head_idx = slab_idx;
            bitmap.set(slot);
        } else {
            self.slab[old_tail as usize].next_idx = slab_idx;
        }
        level.tail_idx = slab_idx;
        level.visible_qty = LotQty(level.visible_qty.0.saturating_add(vis_qty.0));
        level.order_count = level.order_count.saturating_add(1);
    }

    #[inline]
    fn unlink_node(&mut self, slab_idx: u32) {
        let node = self.slab[slab_idx as usize];
        let slot = node.slot_or_next_free as usize;
        if node.prev_idx != NULL_SLAB_INDEX {
            self.slab[node.prev_idx as usize].next_idx = node.next_idx;
        }
        if node.next_idx != NULL_SLAB_INDEX {
            self.slab[node.next_idx as usize].prev_idx = node.prev_idx;
        }
        let (levels, bitmap) = match node.side {
            Side::Buy => (&mut self.bid_levels, &mut self.bid_bitmap),
            Side::Sell => (&mut self.ask_levels, &mut self.ask_bitmap),
        };
        let level = &mut levels[slot];
        if level.head_idx == slab_idx {
            level.head_idx = node.next_idx;
        }
        if level.tail_idx == slab_idx {
            level.tail_idx = node.prev_idx;
        }
        level.visible_qty = LotQty(level.visible_qty.0.saturating_sub(node.remaining_qty.0));
        level.order_count = level.order_count.saturating_sub(1);
        if level.order_count == 0 {
            level.visible_qty = LotQty::ZERO;
            bitmap.clear(slot);
        }
        self.slab[slab_idx as usize].prev_idx = NULL_SLAB_INDEX;
        self.slab[slab_idx as usize].next_idx = NULL_SLAB_INDEX;
    }

    #[inline]
    fn free_slab_node(&mut self, slab_idx: u32) {
        self.slab[slab_idx as usize].remaining_qty = LotQty::ZERO;
        self.slab[slab_idx as usize].hidden_qty = LotQty::ZERO;
        self.slab[slab_idx as usize].slot_or_next_free = self.free_head;
        self.free_head = slab_idx;
        self.active_orders = self.active_orders.saturating_sub(1);
    }

    /// Removes `order_id` completely from the book in $O(1)$ time, returning the removed node.
    ///
    /// # Errors
    ///
    /// Returns [`Error::NotFound`] if `order_id` is not resting on the book.
    pub fn delete_order(&mut self, order_id: VenueOrderId) -> Result<L3OrderNode> {
        let slab_idx = self
            .id_map
            .remove(order_id)
            .ok_or_else(|| Error::NotFound {
                entity: "order",
                id: order_id.0.to_string(),
            })?;
        let snapshot = self.slab[slab_idx as usize];
        self.unlink_node(slab_idx);
        self.free_slab_node(slab_idx);
        Ok(snapshot)
    }

    /// Cancels `cancel_qty` lots from `order_id` (deleting the order if total remaining hits `0`).
    ///
    /// Size reductions preserve exact FIFO queue priority per exchange matching conventions.
    ///
    /// # Errors
    ///
    /// Returns [`Error::NotFound`] or [`Error::Validation`] if `cancel_qty <= 0`.
    pub fn cancel_order(&mut self, order_id: VenueOrderId, cancel_qty: LotQty) -> Result<LotQty> {
        if cancel_qty.0 <= 0 {
            return Err(Error::invalid(
                "l3_book.cancel_qty",
                "cancel_qty must be > 0",
            ));
        }
        let Some(slab_idx) = self.id_map.get(order_id) else {
            return Err(Error::NotFound {
                entity: "order",
                id: order_id.0.to_string(),
            });
        };
        let node = self.slab[slab_idx as usize];
        let total_open = node.remaining_qty.0.saturating_add(node.hidden_qty.0);
        if cancel_qty.0 >= total_open {
            let _ = self.delete_order(order_id)?;
            return Ok(LotQty(total_open));
        }
        // Cancel draws from hidden reserve first, then visible slice, preserving FIFO queue position.
        let cut_hidden = cancel_qty.0.min(node.hidden_qty.0);
        let cut_visible = cancel_qty.0 - cut_hidden;
        self.slab[slab_idx as usize].hidden_qty.0 -= cut_hidden;
        if cut_visible > 0 {
            self.slab[slab_idx as usize].remaining_qty.0 -= cut_visible;
            let slot = node.slot_or_next_free as usize;
            let levels = match node.side {
                Side::Buy => &mut self.bid_levels,
                Side::Sell => &mut self.ask_levels,
            };
            levels[slot].visible_qty.0 = levels[slot].visible_qty.0.saturating_sub(cut_visible);
        }
        Ok(cancel_qty)
    }

    /// Modifies `order_id` to `(new_price, new_total_qty)`.
    ///
    /// - **Same price & strictly smaller quantity:** retains FIFO queue priority in place.
    /// - **Price change or quantity increase:** loses queue priority and moves to FIFO tail.
    ///
    /// # Errors
    ///
    /// Returns [`Error::NotFound`] or [`Error::Validation`] if `new_total_qty <= 0`.
    pub fn modify_order(
        &mut self,
        order_id: VenueOrderId,
        new_price: PriceTicks,
        new_total_qty: LotQty,
    ) -> Result<()> {
        if new_total_qty.0 <= 0 {
            return Err(Error::invalid(
                "l3_book.modify_qty",
                "new_total_qty must be > 0",
            ));
        }
        let Some(slab_idx) = self.id_map.get(order_id) else {
            return Err(Error::NotFound {
                entity: "order",
                id: order_id.0.to_string(),
            });
        };
        let node = self.slab[slab_idx as usize];
        let old_total = node.remaining_qty.0.saturating_add(node.hidden_qty.0);
        if new_price == node.price && new_total_qty.0 <= old_total {
            let delta = old_total - new_total_qty.0;
            if delta > 0 {
                let _ = self.cancel_order(order_id, LotQty(delta))?;
            }
            return Ok(());
        }

        let new_slot = self.resolve_slot(new_price)?;
        self.unlink_node(slab_idx);
        let (vis_qty, hid_qty) = if node.display_peak.0 > 0 {
            let v = new_total_qty.0.min(node.display_peak.0);
            (LotQty(v), LotQty(new_total_qty.0 - v))
        } else {
            (new_total_qty, LotQty::ZERO)
        };
        let entry = &mut self.slab[slab_idx as usize];
        entry.price = new_price;
        entry.remaining_qty = vis_qty;
        entry.hidden_qty = hid_qty;
        entry.slot_or_next_free = new_slot as u32;
        self.push_queue_tail(node.side, new_slot, slab_idx, vis_qty);
        Ok(())
    }

    /// Executes up to `exec_qty` against resting `order_id`, automatically replenishing iceberg
    /// slices at the FIFO tail when visible quantity depletes.
    ///
    /// # Errors
    ///
    /// Returns [`Error::NotFound`] or [`Error::Validation`] if `exec_qty <= 0`.
    pub fn execute_order(&mut self, order_id: VenueOrderId, exec_qty: LotQty) -> Result<LotQty> {
        if exec_qty.0 <= 0 {
            return Err(Error::invalid("l3_book.exec_qty", "exec_qty must be > 0"));
        }
        let Some(slab_idx) = self.id_map.get(order_id) else {
            return Err(Error::NotFound {
                entity: "order",
                id: order_id.0.to_string(),
            });
        };
        let node = self.slab[slab_idx as usize];
        let total_avail = node.remaining_qty.0.saturating_add(node.hidden_qty.0);
        let filled = exec_qty.0.min(total_avail);

        if filled >= total_avail {
            let _ = self.delete_order(order_id)?;
            return Ok(LotQty(filled));
        }

        if filled < node.remaining_qty.0 {
            self.slab[slab_idx as usize].remaining_qty.0 -= filled;
            let slot = node.slot_or_next_free as usize;
            let levels = match node.side {
                Side::Buy => &mut self.bid_levels,
                Side::Sell => &mut self.ask_levels,
            };
            levels[slot].visible_qty.0 = levels[slot].visible_qty.0.saturating_sub(filled);
        } else {
            // Visible slice fully consumed while hidden reserve remains -> replenish peak at tail!
            let spill_into_hidden = filled - node.remaining_qty.0;
            let rem_after = node.hidden_qty.0 - spill_into_hidden;
            let slot = node.slot_or_next_free as usize;
            self.unlink_node(slab_idx);
            let next_vis = rem_after.min(node.display_peak.0.max(1));
            let next_hid = rem_after - next_vis;
            self.slab[slab_idx as usize].remaining_qty = LotQty(next_vis);
            self.slab[slab_idx as usize].hidden_qty = LotQty(next_hid);
            self.push_queue_tail(node.side, slot, slab_idx, LotQty(next_vis));
        }
        Ok(LotQty(filled))
    }

    /// Applies a normalized [`BookEvent`] directly to the L3 slab book.
    ///
    /// # Errors
    ///
    /// Propagates validation or missing-order errors for L3 order mutations.
    pub fn apply_event(&mut self, event: &BookEvent) -> Result<()> {
        match *event {
            BookEvent::AddOrder {
                order_id,
                side,
                price,
                qty,
                ..
            } => self.add_order(order_id, side, price, qty),
            BookEvent::CancelOrder {
                order_id,
                canceled_qty,
                ..
            } => {
                let _ = self.cancel_order(order_id, canceled_qty)?;
                Ok(())
            }
            BookEvent::ExecuteOrder {
                maker_order_id,
                qty,
                ..
            } => {
                if maker_order_id.0 != 0 {
                    let _ = self.execute_order(maker_order_id, qty)?;
                }
                Ok(())
            }
            BookEvent::Clear { .. } => {
                self.clear();
                Ok(())
            }
            BookEvent::UpdateLevel { .. } => Ok(()),
        }
    }

    /// Best bid [`BookLevel`] in $O(1)$ time.
    #[inline]
    #[must_use]
    pub fn best_bid(&self) -> Option<BookLevel> {
        let slot = self.bid_bitmap.max_occupied()?;
        let lvl = self.bid_levels[slot];
        Some(BookLevel {
            price: self.slot_to_price(slot),
            total_qty: lvl.visible_qty,
            order_count: lvl.order_count,
        })
    }

    /// Best ask [`BookLevel`] in $O(1)$ time.
    #[inline]
    #[must_use]
    pub fn best_ask(&self) -> Option<BookLevel> {
        let slot = self.ask_bitmap.min_occupied()?;
        let lvl = self.ask_levels[slot];
        Some(BookLevel {
            price: self.slot_to_price(slot),
            total_qty: lvl.visible_qty,
            order_count: lvl.order_count,
        })
    }

    /// Current [`TopOfBook`] (`BBO`) in $O(1)$ time when both sides are non-empty.
    #[inline]
    #[must_use]
    pub fn top_of_book(&self) -> Option<TopOfBook> {
        Some(TopOfBook {
            bid: self.best_bid()?,
            ask: self.best_ask()?,
        })
    }

    /// Writes up to `out.len()` best price levels on `side` into `out` with **zero allocations**,
    /// returning the number of levels written.
    pub fn depth_levels(&self, side: Side, out: &mut [BookLevel]) -> usize {
        if out.is_empty() {
            return 0;
        }
        let mut written = 0;
        match side {
            Side::Buy => {
                let mut cur = self.bid_bitmap.max_occupied();
                while let Some(slot) = cur {
                    if written >= out.len() {
                        break;
                    }
                    let lvl = self.bid_levels[slot];
                    out[written] = BookLevel {
                        price: self.slot_to_price(slot),
                        total_qty: lvl.visible_qty,
                        order_count: lvl.order_count,
                    };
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
                    let lvl = self.ask_levels[slot];
                    out[written] = BookLevel {
                        price: self.slot_to_price(slot),
                        total_qty: lvl.visible_qty,
                        order_count: lvl.order_count,
                    };
                    written += 1;
                    cur = self.ask_bitmap.next_higher(slot);
                }
            }
        }
        written
    }

    /// Looks up an active resting [`L3OrderNode`] by `order_id` in $O(1)$ time.
    #[must_use]
    pub fn get_order(&self, order_id: VenueOrderId) -> Option<L3OrderNode> {
        let idx = self.id_map.get(order_id)?;
        Some(self.slab[idx as usize])
    }

    /// Computes exact `(qty_ahead, our_visible_qty, qty_behind)` queue placement for `order_id`.
    #[must_use]
    pub fn order_queue_position(&self, order_id: VenueOrderId) -> Option<(LotQty, LotQty, LotQty)> {
        let target_idx = self.id_map.get(order_id)?;
        let target = self.slab[target_idx as usize];
        let slot = target.slot_or_next_free as usize;
        let level = match target.side {
            Side::Buy => self.bid_levels[slot],
            Side::Sell => self.ask_levels[slot],
        };
        let mut ahead = 0_i64;
        let mut cur = level.head_idx;
        while cur != NULL_SLAB_INDEX && cur != target_idx {
            ahead = ahead.saturating_add(self.slab[cur as usize].remaining_qty.0);
            cur = self.slab[cur as usize].next_idx;
        }
        let our = target.remaining_qty.0;
        let behind = level
            .visible_qty
            .0
            .saturating_sub(ahead)
            .saturating_sub(our);
        Some((LotQty(ahead), LotQty(our), LotQty(behind)))
    }

    /// Crate-internal helper exposing the head slab index at the best opposite price level.
    pub(crate) fn best_opposite_head_slot(
        &self,
        aggressor_side: Side,
    ) -> Option<(usize, PriceTicks, u32)> {
        match aggressor_side {
            Side::Buy => {
                let slot = self.ask_bitmap.min_occupied()?;
                Some((
                    slot,
                    self.slot_to_price(slot),
                    self.ask_levels[slot].head_idx,
                ))
            }
            Side::Sell => {
                let slot = self.bid_bitmap.max_occupied()?;
                Some((
                    slot,
                    self.slot_to_price(slot),
                    self.bid_levels[slot].head_idx,
                ))
            }
        }
    }

    /// Crate-internal read access to slab node `idx`.
    pub(crate) fn node_at(&self, idx: u32) -> L3OrderNode {
        self.slab[idx as usize]
    }

    /// Crate-internal total visible liquidity crossable at or better than `limit_price`.
    pub(crate) fn crossable_visible_qty(
        &self,
        aggressor_side: Side,
        limit_price: Option<PriceTicks>,
        exclude_stp_account: Option<AccountId>,
    ) -> LotQty {
        let mut total = 0_i64;
        match aggressor_side {
            Side::Buy => {
                let mut cur_slot = self.ask_bitmap.min_occupied();
                while let Some(slot) = cur_slot {
                    let px = self.slot_to_price(slot);
                    if let Some(lim) = limit_price
                        && px > lim
                    {
                        break;
                    }
                    total = total.saturating_add(self.slot_executable_qty(
                        Side::Sell,
                        slot,
                        exclude_stp_account,
                    ));
                    cur_slot = self.ask_bitmap.next_higher(slot);
                }
            }
            Side::Sell => {
                let mut cur_slot = self.bid_bitmap.max_occupied();
                while let Some(slot) = cur_slot {
                    let px = self.slot_to_price(slot);
                    if let Some(lim) = limit_price
                        && px < lim
                    {
                        break;
                    }
                    total = total.saturating_add(self.slot_executable_qty(
                        Side::Buy,
                        slot,
                        exclude_stp_account,
                    ));
                    cur_slot = self.bid_bitmap.prev_lower(slot);
                }
            }
        }
        LotQty(total)
    }

    fn slot_executable_qty(
        &self,
        resting_side: Side,
        slot: usize,
        exclude_account: Option<AccountId>,
    ) -> i64 {
        let level = match resting_side {
            Side::Buy => self.bid_levels[slot],
            Side::Sell => self.ask_levels[slot],
        };
        let Some(acct) = exclude_account else {
            // Include hidden iceberg quantities when checking FOK fillability
            let mut sum = 0_i64;
            let mut idx = level.head_idx;
            while idx != NULL_SLAB_INDEX {
                let n = self.slab[idx as usize];
                sum = sum
                    .saturating_add(n.remaining_qty.0)
                    .saturating_add(n.hidden_qty.0);
                idx = n.next_idx;
            }
            return sum;
        };
        let mut sum = 0_i64;
        let mut idx = level.head_idx;
        while idx != NULL_SLAB_INDEX {
            let n = self.slab[idx as usize];
            if acct.0 == 0 || n.account_id != acct {
                sum = sum
                    .saturating_add(n.remaining_qty.0)
                    .saturating_add(n.hidden_qty.0);
            }
            idx = n.next_idx;
        }
        sum
    }

    /// Crate-internal level head and visible volume lookup.
    pub(crate) fn level_head_and_visible(&self, resting_side: Side, slot: usize) -> (u32, LotQty) {
        let lvl = match resting_side {
            Side::Buy => self.bid_levels[slot],
            Side::Sell => self.ask_levels[slot],
        };
        (lvl.head_idx, lvl.visible_qty)
    }
}

#[cfg(test)]
mod tests {
    use stratyx_core::{AccountId, LotQty, PriceTicks, Result, Side, SymbolId, VenueOrderId};

    use crate::l2::BookLevel;
    use crate::l3::{L3BookCapacity, L3SlabBook};

    #[test]
    fn l3_slab_book_maintains_fifo_priority_and_bitmap_bbo() -> Result<()> {
        let sym = SymbolId::new("AAPL")?;
        let mut book = L3SlabBook::with_capacity(
            sym,
            L3BookCapacity {
                max_resting_orders: 128,
            },
        )?;

        book.add_order(VenueOrderId(1), Side::Buy, PriceTicks(10_000), LotQty(100))?;
        book.add_order(VenueOrderId(2), Side::Buy, PriceTicks(10_000), LotQty(200))?;
        book.add_order(VenueOrderId(3), Side::Buy, PriceTicks(10_005), LotQty(50))?;
        book.add_order(VenueOrderId(4), Side::Sell, PriceTicks(10_010), LotQty(80))?;
        book.add_order(VenueOrderId(5), Side::Sell, PriceTicks(10_015), LotQty(120))?;

        let bbo = book.top_of_book();
        assert!(bbo.is_some());
        if let Some(top) = bbo {
            assert_eq!(top.bid.price, PriceTicks(10_005));
            assert_eq!(top.bid.total_qty, LotQty(50));
            assert_eq!(top.ask.price, PriceTicks(10_010));
            assert_eq!(top.ask.total_qty, LotQty(80));
        }

        // Queue position of Order 2 behind Order 1 at 10_000
        assert_eq!(
            book.order_queue_position(VenueOrderId(2)),
            Some((LotQty(100), LotQty(200), LotQty(0)))
        );

        // Size-down modify on Order 1 preserves head priority!
        book.modify_order(VenueOrderId(1), PriceTicks(10_000), LotQty(60))?;
        assert_eq!(
            book.order_queue_position(VenueOrderId(2)),
            Some((LotQty(60), LotQty(200), LotQty(0)))
        );

        // Size-up modify on Order 1 loses priority and moves behind Order 2!
        book.modify_order(VenueOrderId(1), PriceTicks(10_000), LotQty(150))?;
        assert_eq!(
            book.order_queue_position(VenueOrderId(2)),
            Some((LotQty(0), LotQty(200), LotQty(150)))
        );

        // Depth levels walk via bitmap
        let mut bids = [BookLevel::default(); 4];
        let n_bids = book.depth_levels(Side::Buy, &mut bids);
        assert_eq!(n_bids, 2);
        assert_eq!(bids[0].price, PriceTicks(10_005));
        assert_eq!(bids[1].price, PriceTicks(10_000));
        assert_eq!(bids[1].total_qty, LotQty(350));
        Ok(())
    }

    #[test]
    fn l3_iceberg_replenishes_at_fifo_tail_and_id_map_survives_heavy_churn() -> Result<()> {
        let sym = SymbolId::new("BTCUSD")?;
        let mut book = L3SlabBook::with_capacity(
            sym,
            L3BookCapacity {
                max_resting_orders: 64,
            },
        )?;

        // Iceberg order #10: total 300, display peak 100 ahead of lit order #11 (qty 50)
        book.add_iceberg_order(
            VenueOrderId(10),
            AccountId(1),
            Side::Sell,
            PriceTicks(50_000),
            LotQty(300),
            Some(LotQty(100)),
        )?;
        book.add_order(VenueOrderId(11), Side::Sell, PriceTicks(50_000), LotQty(50))?;

        // Visible level depth is 100 + 50 = 150, with #10 ahead of #11
        assert_eq!(book.best_ask().map(|l| l.total_qty), Some(LotQty(150)));
        assert_eq!(
            book.order_queue_position(VenueOrderId(11)),
            Some((LotQty(100), LotQty(50), LotQty(0)))
        );

        // Executing 100 against #10 depletes its visible peak -> replenishes 100 at TAIL behind #11!
        let filled = book.execute_order(VenueOrderId(10), LotQty(100))?;
        assert_eq!(filled, LotQty(100));
        assert_eq!(
            book.order_queue_position(VenueOrderId(11)),
            Some((LotQty(0), LotQty(50), LotQty(100)))
        );

        // Heavy add/delete churn across 2,000 IDs in a 64-slot slab (proving zero tombstone leak!)
        book.clear();
        for seq in 1..=2_000_u64 {
            book.add_order(
                VenueOrderId(seq),
                Side::Buy,
                PriceTicks(50_000 - (seq % 20) as i64),
                LotQty(10),
            )?;
            if seq > 32 {
                let _ = book.delete_order(VenueOrderId(seq - 32))?;
            }
        }
        assert_eq!(book.active_order_count(), 32);
        Ok(())
    }
}
