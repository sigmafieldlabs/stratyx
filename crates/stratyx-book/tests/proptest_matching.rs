//! Property-based order-book conservation suites (`proptest`) and microstructure corner-case
//! tests for `stratyx-book` (`U8`).

use proptest::prelude::*;
use stratyx_book::{
    AuctionOrder, Bitmap65536, BookLevel, ConcentratedAmmPool, ConcentratedRange, ConsolidatedBook,
    ConstantProductPool, ContingentOrder, ContingentOrderBook, IncomingOrder, L2Book, L2PriceBook,
    L3BookCapacity, L3SlabBook, LvrTracker, MatchFill, MatchRejectReason, MatchingAlgorithm,
    MatchingEngine, OrderFlags, PegMode, SelfTradePrevention, TimeInForce, TriggerCondition,
    VenueTopQuote, solve_call_auction, tick_to_price,
};
use stratyx_core::{
    AccountId, Bps, FeeSchedule, LotQty, PriceTicks, Result, Side, SymbolId, UnixNanos, VenueId,
    VenueOrderId,
};

fn new_book(sym_str: &str) -> Result<L3SlabBook> {
    let sym = SymbolId::new(sym_str)?;
    let mut book = L3SlabBook::with_capacity(
        sym,
        L3BookCapacity {
            max_resting_orders: 1024,
        },
    )?;
    book.set_anchor_price(PriceTicks(10_000))?;
    Ok(book)
}

fn limit_order(id: u64, acct: u32, side: Side, px: i64, qty: i64) -> IncomingOrder {
    IncomingOrder {
        order_id: VenueOrderId(id),
        account_id: AccountId(acct),
        side,
        limit_price: Some(PriceTicks(px)),
        peg: None,
        qty: LotQty(qty),
        tif: TimeInForce::Gtc,
        flags: OrderFlags::default(),
        stp: SelfTradePrevention::CancelNewest,
    }
}

#[test]
fn bitmap65536_finds_exact_extremes_and_neighbors_across_64bit_word_boundaries() {
    let mut bm = Bitmap65536::new();
    for &slot in &[0_usize, 63, 64, 4095, 4096, 65_535] {
        bm.set(slot);
    }
    assert_eq!(bm.min_occupied(), Some(0));
    assert_eq!(bm.max_occupied(), Some(65_535));
    assert_eq!(bm.next_higher(0), Some(63));
    assert_eq!(bm.next_higher(63), Some(64));
    assert_eq!(bm.next_higher(4095), Some(4096));
    assert_eq!(bm.next_higher(4096), Some(65_535));
    assert_eq!(bm.prev_lower(65_535), Some(4096));
    assert_eq!(bm.prev_lower(4096), Some(4095));
    assert_eq!(bm.prev_lower(64), Some(63));
    assert_eq!(bm.prev_lower(63), Some(0));
    assert_eq!(bm.prev_lower(0), None);
}

#[test]
fn fifo_queue_priority_preserved_on_size_reduction_and_lost_on_size_increase() -> Result<()> {
    let mut book = new_book("AAPL")?;
    book.add_order(VenueOrderId(1), Side::Buy, PriceTicks(10_000), LotQty(100))?;
    book.add_order(VenueOrderId(2), Side::Buy, PriceTicks(10_000), LotQty(100))?;

    // Order #1 reduces size 100 -> 60: stays ahead of #2 (`ahead == 0`)
    book.modify_order(VenueOrderId(1), PriceTicks(10_000), LotQty(60))?;
    assert_eq!(
        book.order_queue_position(VenueOrderId(1)),
        Some((LotQty(0), LotQty(60), LotQty(100)))
    );

    // Order #1 increases size 60 -> 80: loses queue priority, moves behind #2 (`ahead == 100`)!
    book.modify_order(VenueOrderId(1), PriceTicks(10_000), LotQty(80))?;
    assert_eq!(
        book.order_queue_position(VenueOrderId(1)),
        Some((LotQty(100), LotQty(80), LotQty(0)))
    );
    Ok(())
}

#[test]
fn iceberg_visible_slice_depletion_replenishes_at_fifo_tail_behind_lit_peers() -> Result<()> {
    let mut book = new_book("ESZ6")?;
    let mut engine = MatchingEngine::with_capacity(MatchingAlgorithm::PriceTimeFifo, 64);
    let mut fills = [MatchFill::default(); 16];

    // #1 Iceberg total 60, display 20 at 10_000; #2 Lit 30 at 10_000
    let mut ice = limit_order(1, 1, Side::Sell, 10_000, 60);
    ice.flags.display_qty = Some(LotQty(20));
    let _ = engine.process_order(&mut book, &ice, &mut fills)?;
    let _ = engine.process_order(
        &mut book,
        &limit_order(2, 2, Side::Sell, 10_000, 30),
        &mut fills,
    )?;

    // Visible level depth is 20 + 30 = 50 (hidden 40 not displayed!)
    assert_eq!(book.best_ask().map(|l| l.total_qty), Some(LotQty(50)));

    // Aggressive buy for 35 sweeps #1's first 20 peak, then #2's 15 (because #1 replenished to tail!)
    let out = engine.process_order(
        &mut book,
        &limit_order(3, 3, Side::Buy, 10_000, 35),
        &mut fills,
    )?;
    assert_eq!(out.fill_count, 2);
    assert_eq!(fills[0].maker_order_id, VenueOrderId(1));
    assert_eq!(fills[0].qty, LotQty(20));
    assert_eq!(fills[1].maker_order_id, VenueOrderId(2));
    assert_eq!(fills[1].qty, LotQty(15));
    Ok(())
}

#[test]
fn post_only_rejects_crossing_while_post_only_slide_reprices_one_tick_passive() -> Result<()> {
    let mut book = new_book("BTCUSDT")?;
    let mut engine = MatchingEngine::with_capacity(MatchingAlgorithm::PriceTimeFifo, 64);
    let mut fills = [MatchFill::default(); 8];

    book.add_order(VenueOrderId(1), Side::Sell, PriceTicks(10_000), LotQty(50))?;

    // Strict Post-Only crossing buy at 10_005 rejects with PostOnlyWouldCross
    let mut strict_po = limit_order(2, 1, Side::Buy, 10_005, 10);
    strict_po.flags.post_only = true;
    let rej = engine.process_order(&mut book, &strict_po, &mut fills)?;
    assert_eq!(
        rej.reject_reason,
        Some(MatchRejectReason::PostOnlyWouldCross)
    );
    assert_eq!(rej.resting_qty, LotQty::ZERO);

    // Post-Only Slide (`Price-to-Comply`) buy at 10_005 slides passively to `best_ask - 1 = 9_999`!
    let mut slide_po = limit_order(3, 1, Side::Buy, 10_005, 10);
    slide_po.flags.post_only_slide = true;
    let slid = engine.process_order(&mut book, &slide_po, &mut fills)?;
    assert_eq!(slid.reject_reason, None);
    assert_eq!(slid.resting_qty, LotQty(10));
    assert_eq!(book.best_bid().map(|l| l.price), Some(PriceTicks(9_999)));
    Ok(())
}

#[test]
fn ioc_cancels_remainder_and_fok_performs_atomic_all_or_nothing_rollback() -> Result<()> {
    let mut book = new_book("MSFT")?;
    let mut engine = MatchingEngine::with_capacity(MatchingAlgorithm::PriceTimeFifo, 64);
    let mut fills = [MatchFill::default(); 8];

    book.add_order(VenueOrderId(1), Side::Sell, PriceTicks(10_000), LotQty(30))?;
    book.add_order(VenueOrderId(2), Side::Sell, PriceTicks(10_001), LotQty(30))?;

    // FOK for 70 (> 60 available) rejects cleanly without mutating #1 or #2!
    let mut fok_fail = limit_order(3, 2, Side::Buy, 10_005, 70);
    fok_fail.tif = TimeInForce::Fok;
    let out_fail = engine.process_order(&mut book, &fok_fail, &mut fills)?;
    assert_eq!(
        out_fail.reject_reason,
        Some(MatchRejectReason::FokInsufficientLiquidity)
    );
    assert_eq!(book.best_ask().map(|l| l.total_qty), Some(LotQty(30)));

    // IOC for 45 fills 30 @ 10_000 + 15 @ 10_001, canceling nothing since 45 <= 60;
    // then IOC for 50 fills remaining 15 @ 10_001 and cancels 35!
    let mut ioc = limit_order(4, 2, Side::Buy, 10_005, 80);
    ioc.tif = TimeInForce::Ioc;
    let out_ioc = engine.process_order(&mut book, &ioc, &mut fills)?;
    assert_eq!(out_ioc.filled_qty, LotQty(60));
    assert_eq!(out_ioc.canceled_qty, LotQty(20));
    assert_eq!(book.best_ask(), None);
    Ok(())
}

#[test]
fn all_four_self_trade_prevention_modes_enforce_beneficial_owner_isolation() -> Result<()> {
    let mut fills = [MatchFill::default(); 8];
    let mut engine = MatchingEngine::with_capacity(MatchingAlgorithm::PriceTimeFifo, 64);

    // 1. CancelNewest: resting #1 untouched, incoming #2 canceled
    let mut book = new_book("NVDA")?;
    let _ = engine.process_order(
        &mut book,
        &limit_order(1, 77, Side::Sell, 10_000, 40),
        &mut fills,
    )?;
    let mut inc = limit_order(2, 77, Side::Buy, 10_000, 25);
    inc.stp = SelfTradePrevention::CancelNewest;
    let r1 = engine.process_order(&mut book, &inc, &mut fills)?;
    assert_eq!(r1.filled_qty, LotQty::ZERO);
    assert_eq!(book.best_ask().map(|l| l.total_qty), Some(LotQty(40)));

    // 2. CancelOldest: resting #1 deleted, incoming #2 posts/continues
    let mut book2 = new_book("NVDA")?;
    let _ = engine.process_order(
        &mut book2,
        &limit_order(1, 77, Side::Sell, 10_000, 40),
        &mut fills,
    )?;
    let mut inc2 = limit_order(2, 77, Side::Buy, 10_000, 25);
    inc2.stp = SelfTradePrevention::CancelOldest;
    let r2 = engine.process_order(&mut book2, &inc2, &mut fills)?;
    assert_eq!(r2.resting_qty, LotQty(25));
    assert_eq!(book2.best_ask(), None);
    assert_eq!(book2.best_bid().map(|l| l.total_qty), Some(LotQty(25)));

    // 3. CancelBoth: both resting #1 and incoming #2 canceled
    let mut book3 = new_book("NVDA")?;
    let _ = engine.process_order(
        &mut book3,
        &limit_order(1, 77, Side::Sell, 10_000, 40),
        &mut fills,
    )?;
    let mut inc3 = limit_order(2, 77, Side::Buy, 10_000, 25);
    inc3.stp = SelfTradePrevention::CancelBoth;
    let r3 = engine.process_order(&mut book3, &inc3, &mut fills)?;
    assert_eq!(r3.resting_qty, LotQty::ZERO);
    assert_eq!(book3.best_ask(), None);

    // 4. DecrementAndCancel: resting 40 decremented by 25 -> 15 remains, incoming 25 canceled
    let mut book4 = new_book("NVDA")?;
    let _ = engine.process_order(
        &mut book4,
        &limit_order(1, 77, Side::Sell, 10_000, 40),
        &mut fills,
    )?;
    let mut inc4 = limit_order(2, 77, Side::Buy, 10_000, 25);
    inc4.stp = SelfTradePrevention::DecrementAndCancel;
    let r4 = engine.process_order(&mut book4, &inc4, &mut fills)?;
    assert_eq!(r4.filled_qty, LotQty::ZERO);
    assert_eq!(book4.best_ask().map(|l| l.total_qty), Some(LotQty(15)));
    Ok(())
}

#[test]
fn primary_and_midpoint_pegged_orders_anchor_to_live_bbo_without_crossing() -> Result<()> {
    let mut book = new_book("SPY")?;
    let mut engine = MatchingEngine::with_capacity(MatchingAlgorithm::PriceTimeFifo, 64);
    let mut fills = [MatchFill::default(); 8];

    // Empty book rejects peg with PegReferenceUnavailable
    let mut peg_empty = limit_order(1, 1, Side::Buy, 10_000, 10);
    peg_empty.limit_price = None;
    peg_empty.peg = Some(PegMode::PrimaryPeg);
    let out_e = engine.process_order(&mut book, &peg_empty, &mut fills)?;
    assert_eq!(
        out_e.reject_reason,
        Some(MatchRejectReason::PegReferenceUnavailable)
    );

    book.add_order(VenueOrderId(10), Side::Buy, PriceTicks(10_000), LotQty(50))?;
    book.add_order(VenueOrderId(11), Side::Sell, PriceTicks(10_003), LotQty(50))?;

    // Midpoint peg on odd 3-tick spread [10_000, 10_003] rounds inward for Buy -> 10_001
    let mut mid_buy = limit_order(12, 2, Side::Buy, 10_010, 20);
    mid_buy.peg = Some(PegMode::MidpointPeg);
    let _ = engine.process_order(&mut book, &mid_buy, &mut fills)?;
    assert_eq!(book.best_bid().map(|l| l.price), Some(PriceTicks(10_001)));
    Ok(())
}

#[test]
fn cme_pro_rata_with_top_allocates_top_order_then_proportional_shares() -> Result<()> {
    let mut book = new_book("SR3Z6")?;
    let mut engine = MatchingEngine::with_capacity(
        MatchingAlgorithm::ProRataWithTop {
            top_min_qty: LotQty(50),
            pro_rata_min_alloc: LotQty(1),
        },
        64,
    );
    let mut fills = [MatchFill::default(); 16];

    // Top order #1 has 60 (>= 50 top_min_qty), #2 has 100, #3 has 300 at 10_000
    book.add_order(VenueOrderId(1), Side::Sell, PriceTicks(10_000), LotQty(60))?;
    book.add_order(VenueOrderId(2), Side::Sell, PriceTicks(10_000), LotQty(100))?;
    book.add_order(VenueOrderId(3), Side::Sell, PriceTicks(10_000), LotQty(300))?;

    // Aggressive buy for 140: #1 gets 60 (100% top!), remaining 80 split 1:3 between #2 (20) and #3 (60)!
    let out = engine.process_order(
        &mut book,
        &limit_order(99, 9, Side::Buy, 10_000, 140),
        &mut fills,
    )?;
    assert_eq!(out.filled_qty, LotQty(140));
    assert_eq!(fills[0].maker_order_id, VenueOrderId(1));
    assert_eq!(fills[0].qty, LotQty(60));
    assert_eq!(fills[1].qty, LotQty(20));
    assert_eq!(fills[2].qty, LotQty(60));
    Ok(())
}

#[test]
fn walrasian_call_auction_maximizes_matched_volume_and_minimizes_imbalance() -> Result<()> {
    let orders = [
        AuctionOrder {
            order_id: VenueOrderId(1),
            side: Side::Buy,
            limit_price: Some(PriceTicks(10_010)),
            qty: LotQty(100),
        },
        AuctionOrder {
            order_id: VenueOrderId(2),
            side: Side::Buy,
            limit_price: Some(PriceTicks(10_000)),
            qty: LotQty(150),
        },
        AuctionOrder {
            order_id: VenueOrderId(3),
            side: Side::Sell,
            limit_price: Some(PriceTicks(9_995)),
            qty: LotQty(120),
        },
        AuctionOrder {
            order_id: VenueOrderId(4),
            side: Side::Sell,
            limit_price: Some(PriceTicks(10_000)),
            qty: LotQty(130),
        },
    ];
    let res = solve_call_auction(&orders, Some(PriceTicks(10_000)))
        .ok_or_else(|| stratyx_core::Error::invalid("auction", "expected uncrossing price"))?;
    assert_eq!(res.clearing_price, PriceTicks(10_000));
    assert_eq!(res.matched_volume, LotQty(250));
    Ok(())
}

#[test]
fn contingent_order_book_ratchets_trailing_stops_triggers_mit_lit_and_sweeps_gtd() -> Result<()> {
    let mut book = new_book("ETHUSDT")?;
    let mut engine = MatchingEngine::with_capacity(MatchingAlgorithm::PriceTimeFifo, 64);
    let mut cbook = ContingentOrderBook::new();

    book.add_order(VenueOrderId(1), Side::Buy, PriceTicks(9_980), LotQty(100))?;
    book.add_order(VenueOrderId(2), Side::Sell, PriceTicks(10_020), LotQty(100))?;
    cbook.track_resting_gtd(VenueOrderId(1), TimeInForce::Gtd { expire_ns: 5_000 });

    // Park a Sell TrailingStop (offset 15 from 10_000 -> initial stop 9_985) and a Buy MIT at 9_985
    cbook.submit_contingent(
        ContingentOrder {
            order_id: VenueOrderId(10),
            account_id: AccountId(3),
            side: Side::Sell,
            qty: LotQty(20),
            condition: TriggerCondition::TrailingStop {
                trail_offset_ticks: 15,
                limit_offset_ticks: None,
            },
            tif: TimeInForce::Ioc,
            flags: OrderFlags::default(),
            stp: SelfTradePrevention::CancelNewest,
        },
        PriceTicks(10_000),
    )?;
    cbook.submit_contingent(
        ContingentOrder {
            order_id: VenueOrderId(11),
            account_id: AccountId(4),
            side: Side::Buy,
            qty: LotQty(15),
            condition: TriggerCondition::LimitIfTouched {
                touch_price: PriceTicks(9_995),
                limit_price: PriceTicks(10_025),
            },
            tif: TimeInForce::Gtc,
            flags: OrderFlags {
                post_only: false,
                post_only_slide: false,
                display_qty: None,
            },
            stp: SelfTradePrevention::CancelNewest,
        },
        PriceTicks(10_010),
    )?;

    // Price rallies to 10_010 -> sell trailing stop ratchets up to 9_995!
    assert!(
        cbook
            .on_reference_price(PriceTicks(10_010), UnixNanos(1_000), &mut book, &mut engine)?
            .is_empty()
    );
    // Pullback to 9_995 triggers BOTH the ratcheted trailing stop (#10) and the Buy LIT (#11)!
    let acts =
        cbook.on_reference_price(PriceTicks(9_995), UnixNanos(2_000), &mut book, &mut engine)?;
    assert_eq!(acts.len(), 2);
    assert_eq!(cbook.parked_count(), 0);

    // GTD expiry at t=5_000 removes order #1 from L3SlabBook!
    let expired = cbook.sweep_expired_gtd(UnixNanos(5_000), &mut book);
    assert_eq!(expired, vec![VenueOrderId(1)]);
    assert!(book.get_order(VenueOrderId(1)).is_none());
    Ok(())
}

#[test]
fn l2_books_and_consolidated_nbbo_rank_raw_and_fee_netted_venues() -> Result<()> {
    let sym = SymbolId::new("AAPL")?;
    let mut l2 = L2Book::new(sym);
    l2.set_level(Side::Buy, PriceTicks(18_500), LotQty(200), 3);
    l2.set_level(Side::Sell, PriceTicks(18_502), LotQty(100), 2);
    let tob = l2
        .top_of_book()
        .ok_or_else(|| stratyx_core::Error::invalid("tob", "missing"))?;
    assert_eq!(tob.spread_ticks(), 2);
    assert!(tob.microprice_ticks() > 18_501.0); // heavier bid queue pushes Stoikov microprice toward ask!

    let mut flat = L2PriceBook::new(sym);
    flat.set_level(Side::Buy, PriceTicks(18_500), LotQty(50), 1)?;
    flat.set_level(Side::Sell, PriceTicks(18_501), LotQty(50), 1)?;
    assert_eq!(flat.top_of_book().map(|t| t.spread_ticks()), Some(1));

    let mut cons = ConsolidatedBook::with_max_venues(sym, 8);
    // Venue 1: ask 18_502, high 30 bps taker fee -> net ~18_557.5
    // Venue 2: ask 18_503, -20 bps inverted taker rebate -> net ~18_466.0 (cheaper after rebate!)
    cons.upsert_venue(VenueTopQuote {
        venue: VenueId(1),
        fees: FeeSchedule {
            maker_bps: Bps(-20),
            taker_bps: Bps(300),
        },
        bid: Some(tob.bid),
        ask: Some(tob.ask),
    });
    let mut ask2 = tob.ask;
    ask2.price = PriceTicks(18_503);
    cons.upsert_venue(VenueTopQuote {
        venue: VenueId(2),
        fees: FeeSchedule {
            maker_bps: Bps(20),
            taker_bps: Bps(-200),
        },
        bid: Some(tob.bid),
        ask: Some(ask2),
    });
    let net = cons
        .net_fee_nbbo()
        .ok_or_else(|| stratyx_core::Error::invalid("nbbo", "missing"))?;
    assert_eq!(net.best_ask_venue, VenueId(2));
    Ok(())
}

#[test]
fn constant_product_and_concentrated_v3_amm_pools_conserve_invariants_and_track_lvr() -> Result<()>
{
    let mut v2 = ConstantProductPool::new(100.0, 200_000.0, Bps::from_whole_bps(30))?;
    let k_before = v2.reserve0 * v2.reserve1;
    let swap = v2.swap_exact_in(true, 5.0)?;
    assert!(swap.amount_out > 0.0);
    assert!(v2.reserve0 * v2.reserve1 > k_before); // LP fee accretes invariant k!

    let mut v3 = ConcentratedAmmPool::new(2_000.0, Bps::from_whole_bps(5), 10)?;
    v3.mint_range(73_000, 79_000, 250_000.0)?;
    let range = ConcentratedRange::new(tick_to_price(73_000), tick_to_price(79_000), 250_000.0)?;
    let delta_before = range.lp_delta(v3.spot_price());
    let out = v3.swap_exact_in(false, 10_000.0)?; // buy token0 with token1 -> spot rises -> LP delta decreases!
    assert!(out.post_spot_price > 2_000.0);
    assert!(range.lp_delta(v3.spot_price()) < delta_before);

    let mut lvr = LvrTracker::new(range, 2_000.0);
    let step_lvr = lvr.on_spot_move(2_050.0);
    assert!(step_lvr > 0.0);
    Ok(())
}

#[derive(Debug, Clone)]
enum FuzzBookCmd {
    Limit {
        side: Side,
        offset: i64,
        qty: i64,
        post_only: bool,
        post_only_slide: bool,
        ioc: bool,
        iceberg_peak: Option<i64>,
    },
    Market {
        side: Side,
        qty: i64,
    },
    CancelSlot {
        idx: usize,
    },
}

fn arb_cmd() -> impl Strategy<Value = FuzzBookCmd> {
    prop_oneof![
        4 => (
            prop_oneof![Just(Side::Buy), Just(Side::Sell)],
            -12_i64..=12_i64,
            1_i64..=50_i64,
            any::<bool>(),
            any::<bool>(),
            any::<bool>(),
            prop::option::of(1_i64..=15_i64),
        ).prop_map(|(side, offset, qty, post_only, post_only_slide, ioc, peak)| {
            let iceberg_peak = peak.filter(|&p| p <= qty && !post_only);
            FuzzBookCmd::Limit {
                side,
                offset,
                qty,
                post_only,
                post_only_slide,
                ioc,
                iceberg_peak,
            }
        }),
        1 => (prop_oneof![Just(Side::Buy), Just(Side::Sell)], 1_i64..=30_i64)
            .prop_map(|(side, qty)| FuzzBookCmd::Market { side, qty }),
        2 => (0_usize..64_usize).prop_map(|idx| FuzzBookCmd::CancelSlot { idx }),
    ]
}

proptest! {
    #[test]
    fn l3_matching_engine_never_leaves_crossed_book_and_conserves_level_quantities(
        cmds in prop::collection::vec(arb_cmd(), 1..90)
    ) {
        let Ok(mut book) = new_book("PROP") else {
            return Ok(());
        };
        let mut engine = MatchingEngine::with_capacity(MatchingAlgorithm::PriceTimeFifo, 128);
        let mut fills = [MatchFill::default(); 64];
        let mut live_ids: Vec<VenueOrderId> = Vec::new();
        let mut next_oid = 1_u64;

        for cmd in cmds {
            match cmd {
                FuzzBookCmd::Limit {
                    side,
                    offset,
                    qty,
                    post_only,
                    post_only_slide,
                    ioc,
                    iceberg_peak,
                } => {
                    let oid = VenueOrderId(next_oid);
                    next_oid += 1;
                    let order = IncomingOrder {
                        order_id: oid,
                        account_id: AccountId((next_oid % 5 + 1) as u32),
                        side,
                        limit_price: Some(PriceTicks(10_000 + offset)),
                        peg: None,
                        qty: LotQty(qty),
                        tif: if ioc { TimeInForce::Ioc } else { TimeInForce::Gtc },
                        flags: OrderFlags {
                            post_only,
                            post_only_slide,
                            display_qty: iceberg_peak.map(LotQty),
                        },
                        stp: SelfTradePrevention::CancelNewest,
                    };
                    if let Ok(outcome) = engine.process_order(&mut book, &order, &mut fills) {
                        let fill_sum: i64 = fills[..outcome.fill_count].iter().map(|f| f.qty.0).sum();
                        prop_assert_eq!(fill_sum, outcome.filled_qty.0);
                        prop_assert_eq!(
                            outcome.filled_qty.0 + outcome.resting_qty.0 + outcome.canceled_qty.0,
                            qty
                        );
                        if outcome.resting_qty.0 > 0 {
                            live_ids.push(oid);
                        }
                    }
                }
                FuzzBookCmd::Market { side, qty } => {
                    let oid = VenueOrderId(next_oid);
                    next_oid += 1;
                    let order = IncomingOrder {
                        order_id: oid,
                        account_id: AccountId(99),
                        side,
                        limit_price: None,
                        peg: None,
                        qty: LotQty(qty),
                        tif: TimeInForce::Ioc,
                        flags: OrderFlags::default(),
                        stp: SelfTradePrevention::CancelNewest,
                    };
                    if let Ok(outcome) = engine.process_order(&mut book, &order, &mut fills) {
                        let fill_sum: i64 = fills[..outcome.fill_count].iter().map(|f| f.qty.0).sum();
                        prop_assert_eq!(fill_sum, outcome.filled_qty.0);
                    }
                }
                FuzzBookCmd::CancelSlot { idx } => {
                    if !live_ids.is_empty() {
                        let target = live_ids.swap_remove(idx % live_ids.len());
                        let _ = book.delete_order(target);
                    }
                }
            }

            // Invariant 1: Strict uncrossed resting book `best_bid < best_ask`!
            if let (Some(bid), Some(ask)) = (book.best_bid(), book.best_ask()) {
                prop_assert!(
                    bid.price < ask.price,
                    "crossed resting book: bid={:?} >= ask={:?}",
                    bid.price,
                    ask.price
                );
            }

            // Invariant 2: Depth levels strictly monotonic and positive visible quantity!
            let mut depth = [BookLevel::default(); 32];
            let nb = book.depth_levels(Side::Buy, &mut depth);
            for w in depth[..nb].windows(2) {
                prop_assert!(w[0].price > w[1].price);
                prop_assert!(w[0].total_qty.0 > 0 && w[0].order_count > 0);
            }
            let na = book.depth_levels(Side::Sell, &mut depth);
            for w in depth[..na].windows(2) {
                prop_assert!(w[0].price < w[1].price);
                prop_assert!(w[0].total_qty.0 > 0 && w[0].order_count > 0);
            }
        }
    }
}
