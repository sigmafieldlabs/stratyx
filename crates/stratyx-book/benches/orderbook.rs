//! Criterion micro-benchmarks for `stratyx-book` L3 slab insertion/cancellation, FIFO matching,
//! and contingent stop-trigger sweeps.

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use stratyx_book::{
    ContingentOrder, ContingentOrderBook, IncomingOrder, L3BookCapacity, L3SlabBook, MatchFill,
    MatchingAlgorithm, MatchingEngine, OrderFlags, SelfTradePrevention, TimeInForce,
    TriggerCondition,
};
use stratyx_core::{AccountId, LotQty, PriceTicks, Side, SymbolId, UnixNanos, VenueOrderId};

fn l3_slab_add_cancel_cycle(criterion: &mut Criterion) {
    let Ok(sym) = SymbolId::new("AAPL") else {
        return;
    };
    let Ok(mut book) = L3SlabBook::with_capacity(
        sym,
        L3BookCapacity {
            max_resting_orders: 4096,
        },
    ) else {
        return;
    };
    let _ = book.set_anchor_price(PriceTicks(18_500));

    criterion.bench_function("l3_slab_add_and_delete_64", |bencher| {
        bencher.iter(|| {
            for i in 1..=64_u64 {
                let side = if i & 1 == 0 { Side::Buy } else { Side::Sell };
                let px = if side == Side::Buy {
                    PriceTicks(18_500 - (i as i64 % 16) - 1)
                } else {
                    PriceTicks(18_500 + (i as i64 % 16) + 1)
                };
                let _ = book.add_order(VenueOrderId(i), side, black_box(px), LotQty(100));
            }
            let bbo = black_box(book.top_of_book());
            for i in 1..=64_u64 {
                let _ = book.delete_order(VenueOrderId(i));
            }
            bbo
        });
    });
}

fn fifo_matching_sweep(criterion: &mut Criterion) {
    let Ok(sym) = SymbolId::new("ESZ6") else {
        return;
    };
    let Ok(mut book) = L3SlabBook::with_capacity(
        sym,
        L3BookCapacity {
            max_resting_orders: 1024,
        },
    ) else {
        return;
    };
    let _ = book.set_anchor_price(PriceTicks(50_000));
    let mut engine = MatchingEngine::with_capacity(MatchingAlgorithm::PriceTimeFifo, 128);
    let mut fills = [MatchFill::default(); 32];
    let mut seq = 1_u64;

    criterion.bench_function("fifo_match_8_resting_levels", |bencher| {
        bencher.iter(|| {
            let base = seq;
            seq = seq.wrapping_add(16);
            for lvl in 1..=8_u64 {
                let _ = book.add_order(
                    VenueOrderId(base + lvl),
                    Side::Sell,
                    PriceTicks(50_000 + lvl as i64),
                    LotQty(25),
                );
            }
            let incoming = IncomingOrder {
                order_id: VenueOrderId(base + 9),
                account_id: AccountId(1),
                side: Side::Buy,
                limit_price: Some(PriceTicks(50_010)),
                peg: None,
                qty: LotQty(200),
                tif: TimeInForce::Ioc,
                flags: OrderFlags::default(),
                stp: SelfTradePrevention::CancelNewest,
            };
            black_box(engine.process_order(&mut book, &incoming, &mut fills))
        });
    });
}

fn contingent_stop_sweep(criterion: &mut Criterion) {
    let Ok(sym) = SymbolId::new("BTCUSDT") else {
        return;
    };
    let Ok(mut book) = L3SlabBook::with_capacity(
        sym,
        L3BookCapacity {
            max_resting_orders: 512,
        },
    ) else {
        return;
    };
    let _ = book.set_anchor_price(PriceTicks(65_000));
    let mut engine = MatchingEngine::with_capacity(MatchingAlgorithm::PriceTimeFifo, 64);
    let mut cbook = ContingentOrderBook::new();
    let mut seq = 1_u64;

    criterion.bench_function("contingent_trailing_stop_update", |bencher| {
        bencher.iter(|| {
            let base = seq;
            seq = seq.wrapping_add(4);
            let _ = book.add_order(
                VenueOrderId(base),
                Side::Buy,
                PriceTicks(64_950),
                LotQty(10),
            );
            let _ = cbook.submit_contingent(
                ContingentOrder {
                    order_id: VenueOrderId(base + 1),
                    account_id: AccountId(2),
                    side: Side::Sell,
                    qty: LotQty(10),
                    condition: TriggerCondition::TrailingStop {
                        trail_offset_ticks: 20,
                        limit_offset_ticks: None,
                    },
                    tif: TimeInForce::Ioc,
                    flags: OrderFlags::default(),
                    stp: SelfTradePrevention::CancelNewest,
                },
                PriceTicks(65_000),
            );
            let _ = cbook.on_reference_price(
                PriceTicks(65_025),
                UnixNanos(1_000),
                &mut book,
                &mut engine,
            );
            black_box(cbook.on_reference_price(
                PriceTicks(65_000),
                UnixNanos(2_000),
                &mut book,
                &mut engine,
            ))
        });
    });
}

criterion_group!(
    orderbook_benches,
    l3_slab_add_cancel_cycle,
    fifo_matching_sweep,
    contingent_stop_sweep
);
criterion_main!(orderbook_benches);
