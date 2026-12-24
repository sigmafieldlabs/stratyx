use std::collections::BTreeMap;

use stratyx::book::{OrderFlags, SelfTradePrevention};
use stratyx::execution::{
    CarteaJaimungalPegger, HybridSorConfig, TacticalPegInput,
};
use stratyx::oms::{LotAccountingMethod, OmsGroupLink};
use stratyx::prelude::*;

fn main() -> Result<()> {
    let sym = SymbolId::new("AAPL")?;
    let mk_order = |cid: u64, px: i64| Order {
        client_order_id: ClientOrderId(cid),
        venue_order_id: None,
        strategy_id: StrategyId(1),
        account_id: AccountId(1),
        venue_id: VenueId(1),
        symbol: sym,
        side: Side::Sell,
        order_type: OrderType::Limit {
            limit_price: PriceTicks(px),
        },
        tif: TimeInForce::Gtc,
        flags: OrderFlags::default(),
        stp: SelfTradePrevention::CancelNewest,
        original_qty: LotQty(25),
        filled_qty: LotQty::ZERO,
        state: OrderState::New,
        created_ns: UnixNanos(1_000),
    };
    let mut oms = OmsManager::new();
    oms.register_submitted(mk_order(101, 18_600), None)?;
    oms.register_submitted(
        mk_order(102, 18_400),
        Some(OmsGroupLink::OneCancelsOther {
            peer_order_id: ClientOrderId(101),
        }),
    )?;
    let auto_cancels = oms.on_fill(ClientOrderId(102), LotQty(25))?;
    println!("OMS OCO auto-canceled peer IDs: {:?}", auto_cancels);

    let mut marks = BTreeMap::new();
    marks.insert(sym, 196.0);
    for (name, method) in [
        ("FIFO", LotAccountingMethod::Fifo),
        ("LIFO", LotAccountingMethod::Lifo),
        ("AvgCost", LotAccountingMethod::AverageCost),
    ] {
        let mut ledger = AccountLedger::new(100_000.0, method)?;
        let _ = ledger.record_fill(
            sym,
            Side::Buy,
            10.0,
            180.0,
            1.0,
            UnixNanos(10),
        )?;
        let _ = ledger.record_fill(
            sym,
            Side::Buy,
            10.0,
            190.0,
            1.0,
            UnixNanos(20),
        )?;
        let _ = ledger.record_fill(
            sym,
            Side::Sell,
            10.0,
            196.0,
            1.0,
            UnixNanos(30),
        )?;
        println!(
            "Ledger {name:<7} realized=${:6.2} unreal=${:6.2} equity=${:.2}",
            ledger.realized_trading_pnl(),
            ledger.unrealized_pnl(&marks),
            ledger.total_equity(&marks),
        );
    }

    let nbbo = TopOfBook {
        bid: BookLevel {
            price: PriceTicks(18_500),
            total_qty: LotQty(120),
            order_count: 3,
        },
        ask: BookLevel {
            price: PriceTicks(18_504),
            total_qty: LotQty(110),
            order_count: 2,
        },
    };
    let tactic = CarteaJaimungalPegger::default().decide(&TacticalPegInput {
        side: Side::Buy,
        nbbo,
        slice_time_elapsed_frac: 0.20,
        slice_qty_filled_frac: 0.20,
        dark_pool_available: true,
    });
    let venues = [
        VenueQuoteSnapshot {
            venue: VenueId(10),
            executable_price: PriceTicks(18_502),
            available_qty: LotQty(150),
            fees: FeeSchedule {
                maker_bps: Bps(0),
                taker_bps: Bps(10),
            },
            is_dark_midpoint: true,
        },
        VenueQuoteSnapshot {
            venue: VenueId(2),
            executable_price: PriceTicks(18_504),
            available_qty: LotQty(120),
            fees: FeeSchedule {
                maker_bps: Bps(25),
                taker_bps: Bps(-15),
            },
            is_dark_midpoint: false,
        },
    ];
    let slices = SmartOrderRouter::route_hybrid(
        Side::Buy,
        LotQty(200),
        &venues,
        &HybridSorConfig::default(),
    );
    println!("Pegger tactic={tactic:?} routed_slices={}", slices.len());
    for s in slices {
        println!(
            "  venue={} qty={} maq={} eff_ticks={:.2}",
            s.venue.0, s.qty.0, s.min_acceptable_qty.0, s.net_effective_ticks,
        );
    }
    Ok(())
}
