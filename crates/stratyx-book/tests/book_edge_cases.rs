//! Granular single-responsibility boundary and adversarial tests for `stratyx-book` (`U8`).

use stratyx_book::{
    AuctionOrder, BookEvent, BookLevel, ConcentratedAmmPool, ConstantProductPool, ContingentOrder,
    ContingentOrderBook, IncomingOrder, L2Book, L2PriceBook, L3BookCapacity, L3SlabBook, MatchFill,
    MatchRejectReason, MatchingAlgorithm, MatchingEngine, OrderFlags, PegMode, SelfTradePrevention,
    TimeInForce, TriggerCondition, price_to_tick, solve_call_auction, tick_to_price,
};
use stratyx_core::{
    AccountId, Bps, EventTimestamps, LotQty, PriceTicks, Result, Side, SymbolId, UnixNanos,
    VenueOrderId,
};

fn small_book(cap: usize) -> Result<L3SlabBook> {
    let sym = SymbolId::new("TEST")?;
    let mut b = L3SlabBook::with_capacity(
        sym,
        L3BookCapacity {
            max_resting_orders: cap,
        },
    )?;
    b.set_anchor_price(PriceTicks(10_000))?;
    Ok(b)
}

#[test]
fn l3_slab_rejects_capacity_below_sixteen() -> Result<()> {
    let sym = SymbolId::new("TEST")?;
    assert!(
        L3SlabBook::with_capacity(
            sym,
            L3BookCapacity {
                max_resting_orders: 15
            }
        )
        .is_err()
    );
    Ok(())
}

#[test]
fn l3_slab_rejects_reanchoring_when_non_empty() -> Result<()> {
    let mut b = small_book(32)?;
    b.add_order(VenueOrderId(1), Side::Buy, PriceTicks(10_000), LotQty(10))?;
    assert!(b.set_anchor_price(PriceTicks(20_000)).is_err());
    Ok(())
}

#[test]
fn l3_slab_rejects_duplicate_order_id() -> Result<()> {
    let mut b = small_book(32)?;
    b.add_order(VenueOrderId(1), Side::Buy, PriceTicks(10_000), LotQty(10))?;
    assert!(
        b.add_order(VenueOrderId(1), Side::Buy, PriceTicks(10_000), LotQty(10))
            .is_err()
    );
    Ok(())
}

#[test]
fn l3_slab_rejects_zero_or_negative_order_quantity() -> Result<()> {
    let mut b = small_book(32)?;
    assert!(
        b.add_order(VenueOrderId(1), Side::Buy, PriceTicks(10_000), LotQty(0))
            .is_err()
    );
    assert!(
        b.add_order(VenueOrderId(2), Side::Buy, PriceTicks(10_000), LotQty(-5))
            .is_err()
    );
    Ok(())
}

#[test]
fn l3_slab_rejects_out_of_ring_window_price() -> Result<()> {
    let mut b = small_book(32)?;
    assert!(
        b.add_order(
            VenueOrderId(1),
            Side::Buy,
            PriceTicks(1_000_000),
            LotQty(10)
        )
        .is_err()
    );
    Ok(())
}

#[test]
fn l3_slab_enforces_exact_capacity_and_recycles_freed_slots() -> Result<()> {
    let mut b = small_book(16)?;
    for i in 1..=16_u64 {
        b.add_order(VenueOrderId(i), Side::Buy, PriceTicks(10_000), LotQty(1))?;
    }
    assert!(
        b.add_order(VenueOrderId(17), Side::Buy, PriceTicks(10_000), LotQty(1))
            .is_err()
    );
    let _ = b.delete_order(VenueOrderId(8))?;
    assert!(
        b.add_order(VenueOrderId(17), Side::Buy, PriceTicks(10_000), LotQty(1))
            .is_ok()
    );
    assert_eq!(b.active_order_count(), 16);
    Ok(())
}

#[test]
fn l3_slab_delete_missing_order_returns_not_found() -> Result<()> {
    let mut b = small_book(32)?;
    assert!(b.delete_order(VenueOrderId(999)).is_err());
    Ok(())
}

#[test]
fn l3_slab_cancel_rejects_non_positive_qty_and_missing_id() -> Result<()> {
    let mut b = small_book(32)?;
    b.add_order(VenueOrderId(1), Side::Buy, PriceTicks(10_000), LotQty(20))?;
    assert!(b.cancel_order(VenueOrderId(1), LotQty(0)).is_err());
    assert!(b.cancel_order(VenueOrderId(999), LotQty(5)).is_err());
    Ok(())
}

#[test]
fn l3_slab_cancel_exceeding_remaining_deletes_order_completely() -> Result<()> {
    let mut b = small_book(32)?;
    b.add_order(VenueOrderId(1), Side::Buy, PriceTicks(10_000), LotQty(20))?;
    let canceled = b.cancel_order(VenueOrderId(1), LotQty(50))?;
    assert_eq!(canceled, LotQty(20));
    assert_eq!(b.active_order_count(), 0);
    assert_eq!(b.best_bid(), None);
    Ok(())
}

#[test]
fn l3_slab_iceberg_cancel_draws_from_hidden_reserve_before_visible_peak() -> Result<()> {
    let mut b = small_book(32)?;
    b.add_iceberg_order(
        VenueOrderId(1),
        AccountId(1),
        Side::Buy,
        PriceTicks(10_000),
        LotQty(50),
        Some(LotQty(15)),
    )?;
    // Cancel 20 lots -> hidden 35 reduced to 15, visible peak 15 untouched!
    let _ = b.cancel_order(VenueOrderId(1), LotQty(20))?;
    assert_eq!(b.best_bid().map(|l| l.total_qty), Some(LotQty(15)));
    Ok(())
}

#[test]
fn l3_slab_iceberg_rejects_display_qty_zero_or_above_total() -> Result<()> {
    let mut b = small_book(32)?;
    assert!(
        b.add_iceberg_order(
            VenueOrderId(1),
            AccountId(1),
            Side::Buy,
            PriceTicks(10_000),
            LotQty(20),
            Some(LotQty(0)),
        )
        .is_err()
    );
    assert!(
        b.add_iceberg_order(
            VenueOrderId(2),
            AccountId(1),
            Side::Buy,
            PriceTicks(10_000),
            LotQty(20),
            Some(LotQty(25)),
        )
        .is_err()
    );
    Ok(())
}

#[test]
fn l3_slab_modify_rejects_zero_qty_and_unknown_order() -> Result<()> {
    let mut b = small_book(32)?;
    b.add_order(VenueOrderId(1), Side::Buy, PriceTicks(10_000), LotQty(10))?;
    assert!(
        b.modify_order(VenueOrderId(1), PriceTicks(10_000), LotQty(0))
            .is_err()
    );
    assert!(
        b.modify_order(VenueOrderId(2), PriceTicks(10_000), LotQty(10))
            .is_err()
    );
    Ok(())
}

#[test]
fn l3_slab_execute_rejects_zero_qty_and_unknown_order() -> Result<()> {
    let mut b = small_book(32)?;
    b.add_order(VenueOrderId(1), Side::Buy, PriceTicks(10_000), LotQty(10))?;
    assert!(b.execute_order(VenueOrderId(1), LotQty(0)).is_err());
    assert!(b.execute_order(VenueOrderId(2), LotQty(5)).is_err());
    Ok(())
}

#[test]
fn l3_slab_apply_event_clear_resets_book_cleanly() -> Result<()> {
    let mut b = small_book(32)?;
    let sym = b.symbol();
    b.add_order(VenueOrderId(1), Side::Buy, PriceTicks(10_000), LotQty(10))?;
    b.apply_event(&BookEvent::Clear { symbol: sym })?;
    assert_eq!(b.active_order_count(), 0);
    assert_eq!(b.top_of_book(), None);
    Ok(())
}

#[test]
fn l3_slab_apply_event_handles_add_cancel_and_execute_transitions() -> Result<()> {
    let mut b = small_book(32)?;
    let sym = b.symbol();
    let ts = EventTimestamps::default();
    b.apply_event(&BookEvent::AddOrder {
        symbol: sym,
        order_id: VenueOrderId(1),
        side: Side::Sell,
        price: PriceTicks(10_005),
        qty: LotQty(30),
        timestamps: ts,
    })?;
    b.apply_event(&BookEvent::CancelOrder {
        symbol: sym,
        order_id: VenueOrderId(1),
        canceled_qty: LotQty(10),
        timestamps: ts,
    })?;
    b.apply_event(&BookEvent::ExecuteOrder {
        symbol: sym,
        maker_order_id: VenueOrderId(1),
        aggressor_side: Side::Buy,
        price: PriceTicks(10_005),
        qty: LotQty(20),
        timestamps: ts,
    })?;
    assert_eq!(b.active_order_count(), 0);
    Ok(())
}

#[test]
fn l3_slab_depth_levels_handles_empty_slice_gracefully() -> Result<()> {
    let mut b = small_book(32)?;
    b.add_order(VenueOrderId(1), Side::Buy, PriceTicks(10_000), LotQty(10))?;
    let mut empty: [BookLevel; 0] = [];
    assert_eq!(b.depth_levels(Side::Buy, &mut empty), 0);
    Ok(())
}

#[test]
fn matching_engine_market_order_on_empty_book_cancels_with_no_liquidity_reason() -> Result<()> {
    let mut b = small_book(32)?;
    let mut eng = MatchingEngine::with_capacity(MatchingAlgorithm::PriceTimeFifo, 32);
    let mut fills = [MatchFill::default(); 4];
    let out = eng.process_order(
        &mut b,
        &IncomingOrder {
            order_id: VenueOrderId(1),
            account_id: AccountId(1),
            side: Side::Buy,
            limit_price: None,
            peg: None,
            qty: LotQty(10),
            tif: TimeInForce::Ioc,
            flags: OrderFlags::default(),
            stp: SelfTradePrevention::CancelNewest,
        },
        &mut fills,
    )?;
    assert_eq!(
        out.reject_reason,
        Some(MatchRejectReason::MarketOrderNoLiquidity)
    );
    Ok(())
}

#[test]
fn matching_engine_sell_post_only_slide_reprices_one_tick_above_best_bid() -> Result<()> {
    let mut b = small_book(32)?;
    let mut eng = MatchingEngine::with_capacity(MatchingAlgorithm::PriceTimeFifo, 32);
    let mut fills = [MatchFill::default(); 4];
    b.add_order(VenueOrderId(1), Side::Buy, PriceTicks(10_000), LotQty(20))?;
    let out = eng.process_order(
        &mut b,
        &IncomingOrder {
            order_id: VenueOrderId(2),
            account_id: AccountId(2),
            side: Side::Sell,
            limit_price: Some(PriceTicks(9_995)),
            peg: None,
            qty: LotQty(10),
            tif: TimeInForce::Gtc,
            flags: OrderFlags {
                post_only: false,
                post_only_slide: true,
                display_qty: None,
            },
            stp: SelfTradePrevention::CancelNewest,
        },
        &mut fills,
    )?;
    assert_eq!(out.resting_qty, LotQty(10));
    assert_eq!(b.best_ask().map(|l| l.price), Some(PriceTicks(10_001)));
    Ok(())
}

#[test]
fn matching_engine_primary_peg_sell_joins_best_ask() -> Result<()> {
    let mut b = small_book(32)?;
    let mut eng = MatchingEngine::with_capacity(MatchingAlgorithm::PriceTimeFifo, 32);
    let mut fills = [MatchFill::default(); 4];
    b.add_order(VenueOrderId(1), Side::Sell, PriceTicks(10_005), LotQty(20))?;
    let out = eng.process_order(
        &mut b,
        &IncomingOrder {
            order_id: VenueOrderId(2),
            account_id: AccountId(2),
            side: Side::Sell,
            limit_price: None,
            peg: Some(PegMode::PrimaryPeg),
            qty: LotQty(15),
            tif: TimeInForce::Gtc,
            flags: OrderFlags::default(),
            stp: SelfTradePrevention::CancelNewest,
        },
        &mut fills,
    )?;
    assert_eq!(out.resting_qty, LotQty(15));
    assert_eq!(b.best_ask().map(|l| l.total_qty), Some(LotQty(35)));
    Ok(())
}

#[test]
fn call_auction_returns_none_when_buy_and_sell_curves_do_not_cross() {
    let uncrossed = [
        AuctionOrder {
            order_id: VenueOrderId(1),
            side: Side::Buy,
            limit_price: Some(PriceTicks(9_990)),
            qty: LotQty(100),
        },
        AuctionOrder {
            order_id: VenueOrderId(2),
            side: Side::Sell,
            limit_price: Some(PriceTicks(10_010)),
            qty: LotQty(100),
        },
    ];
    assert_eq!(solve_call_auction(&uncrossed, None), None);
}

#[test]
fn contingent_book_rejects_duplicate_id_and_zero_qty_and_invalid_trailing_offset() {
    let mut cb = ContingentOrderBook::new();
    let base = ContingentOrder {
        order_id: VenueOrderId(1),
        account_id: AccountId(1),
        side: Side::Buy,
        qty: LotQty(0),
        condition: TriggerCondition::StopMarket {
            stop_price: PriceTicks(10_050),
        },
        tif: TimeInForce::Ioc,
        flags: OrderFlags::default(),
        stp: SelfTradePrevention::CancelNewest,
    };
    assert!(cb.submit_contingent(base, PriceTicks(10_000)).is_err());

    let mut valid = base;
    valid.qty = LotQty(10);
    assert!(cb.submit_contingent(valid, PriceTicks(10_000)).is_ok());
    assert!(cb.submit_contingent(valid, PriceTicks(10_000)).is_err());

    let bad_trail = ContingentOrder {
        order_id: VenueOrderId(2),
        condition: TriggerCondition::TrailingStop {
            trail_offset_ticks: 0,
            limit_offset_ticks: None,
        },
        ..valid
    };
    assert!(cb.submit_contingent(bad_trail, PriceTicks(10_000)).is_err());
}

#[test]
fn contingent_buy_trailing_stop_ratchets_down_on_selloff_and_triggers_on_rebound() -> Result<()> {
    let mut b = small_book(32)?;
    b.add_order(VenueOrderId(1), Side::Sell, PriceTicks(10_020), LotQty(50))?;
    let mut eng = MatchingEngine::with_capacity(MatchingAlgorithm::PriceTimeFifo, 32);
    let mut cb = ContingentOrderBook::new();

    cb.submit_contingent(
        ContingentOrder {
            order_id: VenueOrderId(10),
            account_id: AccountId(1),
            side: Side::Buy,
            qty: LotQty(10),
            condition: TriggerCondition::TrailingStop {
                trail_offset_ticks: 15,
                limit_offset_ticks: Some(25),
            },
            tif: TimeInForce::Ioc,
            flags: OrderFlags::default(),
            stp: SelfTradePrevention::CancelNewest,
        },
        PriceTicks(10_010), // initial stop = 10_025
    )?;

    // Price drops to 9_990 -> buy trailing stop ratchets down to 9_990 + 15 = 10_005!
    assert!(
        cb.on_reference_price(PriceTicks(9_990), UnixNanos(1_000), &mut b, &mut eng)?
            .is_empty()
    );
    // Rebound to 10_005 elects buy trailing stop-limit (limit = 10_005 + 25 = 10_030) -> fills @ 10_020!
    let acts = cb.on_reference_price(PriceTicks(10_005), UnixNanos(2_000), &mut b, &mut eng)?;
    assert_eq!(acts.len(), 1);
    assert_eq!(acts[0].outcome.filled_qty, LotQty(10));
    Ok(())
}

#[test]
fn l2_book_zero_qty_update_deletes_price_level() -> Result<()> {
    let sym = SymbolId::new("AAPL")?;
    let mut l2 = L2Book::new(sym);
    l2.set_level(Side::Buy, PriceTicks(10_000), LotQty(50), 1);
    l2.set_level(Side::Buy, PriceTicks(10_000), LotQty(0), 0);
    assert_eq!(l2.top_of_book(), None);

    let mut flat = L2PriceBook::new(sym);
    flat.set_level(Side::Sell, PriceTicks(10_005), LotQty(20), 1)?;
    flat.set_level(Side::Sell, PriceTicks(10_005), LotQty(0), 0)?;
    assert_eq!(flat.top_of_book(), None);
    Ok(())
}

#[test]
fn uniswap_tick_and_price_bijection_and_validation_bounds_hold() {
    assert!(ConstantProductPool::new(0.0, 100.0, Bps(30)).is_err());
    assert!(ConcentratedAmmPool::new(-1.0, Bps(5), 10).is_err());
    let t = price_to_tick(2_500.0);
    let p = tick_to_price(t);
    assert!((p - 2_500.0).abs() / 2_500.0 < 0.001);
}
