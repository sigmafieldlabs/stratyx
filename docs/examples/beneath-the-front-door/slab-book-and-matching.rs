use stratyx::book::{
    ContingentOrder, ContingentOrderBook, OrderFlags, SelfTradePrevention,
    TriggerCondition,
};
use stratyx::prelude::*;

fn main() -> Result<()> {
    let sym = SymbolId::new("AAPL")?;
    let cap = L3BookCapacity {
        max_resting_orders: 256,
    };
    let mut book = L3SlabBook::with_capacity(sym, cap)?;
    let mut matcher =
        MatchingEngine::with_capacity(MatchingAlgorithm::PriceTimeFifo, 64);
    let mut fills = [MatchFill::default(); 16];

    book.add_order(
        VenueOrderId(1),
        Side::Buy,
        PriceTicks(18_500),
        LotQty(100),
    )?;
    book.add_iceberg_order(
        VenueOrderId(2),
        AccountId(10),
        Side::Sell,
        PriceTicks(18_502),
        LotQty(120),
        Some(LotQty(40)),
    )?;

    let slide_buy = IncomingOrder {
        order_id: VenueOrderId(10),
        account_id: AccountId(20),
        side: Side::Buy,
        limit_price: Some(PriceTicks(18_505)),
        peg: None,
        qty: LotQty(30),
        tif: TimeInForce::Gtc,
        flags: OrderFlags {
            post_only: true,
            post_only_slide: true,
            display_qty: None,
        },
        stp: SelfTradePrevention::CancelNewest,
    };
    let out_slide = matcher.process_order(&mut book, &slide_buy, &mut fills)?;
    let bbo = book
        .top_of_book()
        .ok_or_else(|| Error::invalid("bbo", "missing top of book"))?;
    println!(
        "PostOnlySlide: resting={} best_bid={} best_ask={} (vis_ask={})",
        out_slide.resting_qty.0,
        bbo.bid.price.0,
        bbo.ask.price.0,
        bbo.ask.total_qty.0,
    );

    let sweep = IncomingOrder {
        order_id: VenueOrderId(11),
        account_id: AccountId(21),
        side: Side::Buy,
        limit_price: Some(PriceTicks(18_502)),
        peg: None,
        qty: LotQty(60),
        tif: TimeInForce::Ioc,
        flags: OrderFlags::default(),
        stp: SelfTradePrevention::CancelNewest,
    };
    let out_sweep = matcher.process_order(&mut book, &sweep, &mut fills)?;
    let rem_ask = book.best_ask().map_or(0, |l| l.total_qty.0);
    println!(
        "IcebergSweep: filled={} fill_events={} replenished_vis_ask={rem_ask}",
        out_sweep.filled_qty.0, out_sweep.fill_count,
    );

    let mut triggers = ContingentOrderBook::new();
    triggers.submit_contingent(
        ContingentOrder {
            order_id: VenueOrderId(20),
            account_id: AccountId(30),
            side: Side::Sell,
            qty: LotQty(25),
            condition: TriggerCondition::TrailingStop {
                trail_offset_ticks: 15,
                limit_offset_ticks: None,
            },
            tif: TimeInForce::Ioc,
            flags: OrderFlags::default(),
            stp: SelfTradePrevention::None,
        },
        PriceTicks(18_502),
    )?;
    let rally = triggers.on_reference_price(
        PriceTicks(18_516),
        UnixNanos(1_000),
        &mut book,
        &mut matcher,
    )?;
    let pullback = triggers.on_reference_price(
        PriceTicks(18_501),
        UnixNanos(2_000),
        &mut book,
        &mut matcher,
    )?;
    println!(
        "TrailingStop: rally_elected={} pullback_elected={} filled={}",
        rally.len(),
        pullback.len(),
        pullback[0].outcome.filled_qty.0,
    );
    Ok(())
}
