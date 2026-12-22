//! Thread-isolated `GlobalAlloc` counting harness proving **zero dynamic heap allocations**
//! across Stratyx's steady-state L2/L3 order-book, matching-engine, wire-protocol, pre-trade
//! risk-gate, and quoting hot paths (`P1` exit gate).
//!
//! All published Stratyx library crates enforce `unsafe_code = "forbid"`; this unpublished CI
//! verification crate contains the minimal `GlobalAlloc` wrapper delegating directly to
//! [`std::alloc::System`].

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    static THREAD_ALLOC_COUNT: Cell<usize> = const { Cell::new(0) };
}

/// System allocator wrapper counting per-thread heap allocations without cross-thread contention.
pub struct ThreadCountingAllocator;

// SAFETY: Delegates `alloc`, `dealloc`, `alloc_zeroed`, and `realloc` directly to `std::alloc::System`
// while incrementing a `const`-initialized thread-local `Cell<usize>`.
unsafe impl GlobalAlloc for ThreadCountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        THREAD_ALLOC_COUNT.with(|c| c.set(c.get().saturating_add(1)));
        // SAFETY: Forwards exact `layout` invariant to `System::alloc`.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: Forwards exact `(ptr, layout)` invariant to `System::dealloc`.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        THREAD_ALLOC_COUNT.with(|c| c.set(c.get().saturating_add(1)));
        // SAFETY: Forwards exact `layout` invariant to `System::alloc_zeroed`.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        THREAD_ALLOC_COUNT.with(|c| c.set(c.get().saturating_add(1)));
        // SAFETY: Forwards exact `(ptr, layout, new_size)` invariant to `System::realloc`.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL_AUDITOR: ThreadCountingAllocator = ThreadCountingAllocator;

/// Executes `op` and returns `(result, heap_allocations_performed_on_current_thread)`.
pub fn measure_thread_allocs<T>(op: impl FnOnce() -> T) -> (T, usize) {
    // Prime TLS slot before zeroing baseline
    THREAD_ALLOC_COUNT.with(|c| c.set(0));
    let out = op();
    let count = THREAD_ALLOC_COUNT.with(Cell::get);
    (out, count)
}

#[cfg(test)]
mod tests {
    use stratyx_book::{
        BookLevel, IncomingOrder, L2PriceBook, L3BookCapacity, L3SlabBook, MatchFill,
        MatchingAlgorithm, MatchingEngine, OrderFlags, SelfTradePrevention, TimeInForce,
    };
    use stratyx_core::{
        AccountId, Bps, ClientOrderId, EventTimestamps, LotQty, PriceTicks, Result, Side, SymbolId,
        UnixNanos, VenueOrderId,
    };
    use stratyx_oms::{
        KillSwitch, LimitOrderRiskInput, PositionTracker, PreTradeRiskGate, PreTradeRiskLimits,
    };
    use stratyx_signals::{HawkesIntensity, KalmanPairFilter};
    use stratyx_strategy::{AsQuoteEngine, AsQuoteParams};
    use stratyx_wire::{
        FixNewOrderSingle, FixSessionHeader, FixTagCursor, HdrLatencyHistogram, ItchAddOrder,
        ItchHeader, ItchMessage, ItchMessageType, JournalReader, MoldUdp64Cursor, MoldUdp64Header,
        SbeBookLevelEntry, SbeGroupCursor, SbeGroupHeader, SbeMdUpdateAction, SbeMessageHeader,
        SbePriceNull9, append_journal_frame, encode_fix_new_order_single, parse_fix_decimal_scaled,
    };

    use crate::measure_thread_allocs;

    #[test]
    fn l3_slab_book_and_l2_price_book_perform_zero_hot_path_allocations() -> Result<()> {
        let sym = SymbolId::new("AAPL")?;
        let mut l3 = L3SlabBook::with_capacity(
            sym,
            L3BookCapacity {
                max_resting_orders: 512,
            },
        )?;
        l3.set_anchor_price(PriceTicks(20_000))?;
        let mut l2 = L2PriceBook::new(sym);
        l2.set_level(Side::Buy, PriceTicks(20_000), LotQty(100), 1)?;
        l2.clear();
        let mut depth_buf = [BookLevel::default(); 8];

        let (res, allocs) = measure_thread_allocs(|| -> Result<()> {
            for iter in 1..=2_000_u64 {
                let bid_id = VenueOrderId(iter * 2);
                let ask_id = VenueOrderId(iter * 2 + 1);
                let bid_px = PriceTicks(19_990 + (iter % 8) as i64);
                let ask_px = PriceTicks(20_005 + (iter % 8) as i64);

                l3.add_iceberg_order(
                    bid_id,
                    AccountId(1),
                    Side::Buy,
                    bid_px,
                    LotQty(200),
                    Some(LotQty(50)),
                )?;
                l3.add_order(ask_id, Side::Sell, ask_px, LotQty(100))?;
                let _ = l3.top_of_book();
                let _ = l3.depth_levels(Side::Buy, &mut depth_buf);
                let _ = l3.order_queue_position(bid_id);
                let _ = l3.execute_order(bid_id, LotQty(60))?;
                l3.modify_order(ask_id, PriceTicks(20_006), LotQty(120))?;
                let _ = l3.delete_order(bid_id)?;
                let _ = l3.delete_order(ask_id)?;

                l2.set_level(Side::Buy, bid_px, LotQty(300), 4)?;
                l2.set_level(Side::Sell, ask_px, LotQty(200), 3)?;
                let _ = l2.multi_level_imbalance(4, 0.7);
                l2.set_level(Side::Buy, bid_px, LotQty::ZERO, 0)?;
                l2.set_level(Side::Sell, ask_px, LotQty::ZERO, 0)?;
            }
            Ok(())
        });

        res?;
        assert_eq!(allocs, 0);
        Ok(())
    }

    #[test]
    fn fifo_and_pro_rata_matching_engines_perform_zero_hot_path_allocations() -> Result<()> {
        let sym = SymbolId::new("SR3Z6")?;
        let mut book = L3SlabBook::with_capacity(
            sym,
            L3BookCapacity {
                max_resting_orders: 512,
            },
        )?;
        book.set_anchor_price(PriceTicks(9_500))?;

        let mut fifo = MatchingEngine::with_capacity(MatchingAlgorithm::PriceTimeFifo, 64);
        let mut pro_rata = MatchingEngine::with_capacity(
            MatchingAlgorithm::ProRataWithTop {
                top_min_qty: LotQty(25),
                pro_rata_min_alloc: LotQty(1),
            },
            64,
        );
        let mut fills = [MatchFill::default(); 32];

        let (res, allocs) = measure_thread_allocs(|| -> Result<()> {
            for round in 1..=500_u64 {
                let base_id = round * 10;
                for k in 0..3_u64 {
                    let resting = IncomingOrder {
                        order_id: VenueOrderId(base_id + k),
                        account_id: AccountId(1),
                        side: Side::Sell,
                        limit_price: Some(PriceTicks(9_502)),
                        peg: None,
                        qty: LotQty(40),
                        tif: TimeInForce::Gtc,
                        flags: OrderFlags::default(),
                        stp: SelfTradePrevention::None,
                    };
                    let _ = pro_rata.process_order(&mut book, &resting, &mut fills)?;
                }
                let sweep = IncomingOrder {
                    order_id: VenueOrderId(base_id + 9),
                    account_id: AccountId(2),
                    side: Side::Buy,
                    limit_price: Some(PriceTicks(9_502)),
                    peg: None,
                    qty: LotQty(120),
                    tif: TimeInForce::Ioc,
                    flags: OrderFlags::default(),
                    stp: SelfTradePrevention::CancelNewest,
                };
                if round % 2 == 0 {
                    let _ = pro_rata.process_order(&mut book, &sweep, &mut fills)?;
                } else {
                    let _ = fifo.process_order(&mut book, &sweep, &mut fills)?;
                }
            }
            Ok(())
        });

        res?;
        assert_eq!(allocs, 0);
        Ok(())
    }

    #[test]
    fn wire_codecs_risk_gate_signals_and_quoter_perform_zero_hot_path_allocations() -> Result<()> {
        let sym = SymbolId::new("AAPL")?;

        // Pre-build reusable wire packet buffers outside the measured hot loop
        let add = ItchAddOrder {
            header: ItchHeader {
                msg_type: ItchMessageType::AddOrder,
                stock_locate: 1,
                tracking_number: 1,
                timestamp_ns: UnixNanos(1_000),
            },
            order_ref: VenueOrderId(1),
            side: Side::Buy,
            shares: 100,
            stock_ascii: *b"AAPL    ",
            price_raw_1e4: 1_500_000,
            mpid: None,
        };
        let itch_raw = add.encode_no_mpid();
        let mold = MoldUdp64Header {
            session: *b"SESS000001",
            sequence_number: 1,
            message_count: 1,
        };
        let mut udp_pkt = [0_u8; 58];
        udp_pkt[0..20].copy_from_slice(&mold.encode());
        udp_pkt[20..22].copy_from_slice(&(itch_raw.len() as u16).to_be_bytes());
        udp_pkt[22..58].copy_from_slice(&itch_raw);

        let mut sbe_pkt = [0_u8; 32];
        sbe_pkt[0..8].copy_from_slice(
            &SbeMessageHeader {
                block_length: 0,
                template_id: 46,
                schema_id: 1,
                version: 12,
            }
            .encode(),
        );
        sbe_pkt[8..12].copy_from_slice(
            &SbeGroupHeader {
                block_length: 20,
                num_in_group: 1,
            }
            .encode(),
        );
        sbe_pkt[12..32].copy_from_slice(
            &SbeBookLevelEntry {
                price: SbePriceNull9(1_000_000_000),
                entry_size: 10,
                number_of_orders: 2,
                price_level: 1,
                update_action: SbeMdUpdateAction::New,
                side: Side::Buy,
            }
            .encode(),
        );

        let mut fix_buf = [0_u8; 256];
        let mut journal_buf = [0_u8; 128];
        let mut hist = HdrLatencyHistogram::new();
        let gate = PreTradeRiskGate::new(PreTradeRiskLimits {
            max_order_qty: LotQty(1_000),
            max_position_qty: LotQty(5_000),
            price_collar_bps: Bps::from_whole_bps(100),
            max_drawdown_cash: 25_000.0,
        });
        let ks = KillSwitch::new();
        let pos = PositionTracker::default();
        let quoter = AsQuoteEngine::new(AsQuoteParams {
            risk_aversion_gamma: 0.05,
            volatility_ticks_per_sqrt_sec: 1.5,
            intensity_kappa: 1.2,
            horizon_sec: 10.0,
            toxicity_multiplier: 1.0,
        })?;
        let mut kalman = KalmanPairFilter::new(1.0, 1.0, 1e-4, 1e-2)?;
        let mut hawkes = HawkesIntensity::new(1.0, 0.4, 1.5)?;

        let (res, allocs) = measure_thread_allocs(|| -> Result<()> {
            for seq in 1..=1_000_u64 {
                // 1. MoldUDP64 + ITCH 5.0 decode
                let mut mcur = MoldUdp64Cursor::new(&udp_pkt)?;
                if let Some((_, slice)) = mcur.next_block()? {
                    let msg = ItchMessage::decode(slice)?;
                    let _ = msg.to_book_event(sym, 100, UnixNanos(seq), UnixNanos(seq));
                }

                // 2. CME SBE decode
                let _ = SbeMessageHeader::decode(&sbe_pkt)?;
                let mut gcur = SbeGroupCursor::new(&sbe_pkt[8..])?;
                if let Some(eb) = gcur.next_entry_bytes() {
                    let de = SbeBookLevelEntry::decode(eb)?;
                    let _ = de.to_book_event(sym, 250_000_000, EventTimestamps::default());
                }

                // 3. Signal + Quote + Pre-Trade Risk Firewall
                let _ = hawkes.on_arrival(UnixNanos(seq * 1_000));
                let _ = kalman.update(100.0, 150.0);
                let quotes = quoter.quote(15_000.0, 0.0);
                let mask = gate.check_limit_order(
                    &ks,
                    &pos,
                    &LimitOrderRiskInput {
                        side: Side::Buy,
                        qty: LotQty(100),
                        limit_price: quotes.bid_ticks,
                        reference_price: PriceTicks(15_000),
                        intraday_drawdown_cash: 0.0,
                    },
                );
                assert!(mask.is_pass());

                // 4. Outbound stack FIX 4.4 encode + inbound zero-heap FIX tag scan
                let session = FixSessionHeader {
                    begin_string: b"FIX.4.4",
                    sender_comp_id: b"STRX",
                    target_comp_id: b"EXCH",
                    msg_seq_num: seq,
                    sending_time_utc: b"20261221-06:30:00.000",
                };
                let nos = FixNewOrderSingle {
                    cl_ord_id: ClientOrderId(seq),
                    symbol: b"AAPL",
                    side: Side::Buy,
                    qty: LotQty(100),
                    limit_price: Some((quotes.bid_ticks, 2)),
                    tif: TimeInForce::Ioc,
                };
                let n_fix = encode_fix_new_order_single(&session, &nos, &mut fix_buf)?;
                let mut fcur = FixTagCursor::new(&fix_buf[..n_fix]);
                while let Some(f) = fcur.next_field()? {
                    if f.tag == 44 {
                        let _ = parse_fix_decimal_scaled(f.value, 2)?;
                    }
                }

                // 5. Binary event journal & HDR latency histogram
                let jlen = append_journal_frame(&mut journal_buf, 2, seq, UnixNanos(seq), b"OK")?;
                let mut jread = JournalReader::new(&journal_buf[..jlen]);
                let _ = jread.next_frame()?;
                hist.record_ns(180);
            }
            Ok(())
        });

        res?;
        assert_eq!(allocs, 0);
        Ok(())
    }
}
