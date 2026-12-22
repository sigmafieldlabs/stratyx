//! End-to-end zero-allocation wire-to-wire Tick-to-Trade latency (`p50`/`p99`/`p99.9`), binary
//! market-data wire codec (`NASDAQ ITCH 5.0` & `CME MDP 3.0 SBE`), closed-form Almgren-Chriss
//! optimal execution, and closed-loop reactive L3 MBO simulation throughput benchmarks.

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use stratyx::book::{BookEvent, L3BookCapacity, L3SlabBook, OrderFlags, TopOfBook};
use stratyx::execution::almgren_chriss_inventory_schedule;
use stratyx::oms::{
    KillSwitch, LimitOrderRiskInput, OrderType, PositionTracker, PreTradeRiskGate,
    PreTradeRiskLimits,
};
use stratyx::prelude::*;
use stratyx::signals::{HawkesIntensity, KalmanPairFilter};
use stratyx::sim::{MultiVenueFeedEvent, MultiVenueSimulator, VenueEndpointConfig};
use stratyx::strategy::{AsQuoteEngine, AsQuoteParams, OrderCommand, Strategy, StrategyContext};
use stratyx::wire::{
    FixNewOrderSingle, FixSessionHeader, ItchAddOrder, ItchHeader, ItchMessage, ItchMessageType,
    MoldUdp64Cursor, MoldUdp64Header, SbeBookLevelEntry, SbeGroupCursor, SbeGroupHeader,
    SbeMdUpdateAction, SbeMessageHeader, SbePriceNull9, encode_fix_new_order_single,
};
use stratyx_core::{Bps, ClientOrderId, EventTimestamps, UnixNanos, VenueOrderId};

fn build_mold_itch_packet() -> [u8; 58] {
    let add = ItchAddOrder {
        header: ItchHeader {
            msg_type: ItchMessageType::AddOrder,
            stock_locate: 1,
            tracking_number: 1,
            timestamp_ns: UnixNanos(34_200_000_000_000),
        },
        order_ref: VenueOrderId(10_001),
        side: Side::Buy,
        shares: 100,
        stock_ascii: *b"AAPL    ",
        price_raw_1e4: 1_850_100,
        mpid: None,
    };
    let itch_raw = add.encode_no_mpid();
    let mold = MoldUdp64Header {
        session: *b"NASDAQ2026",
        sequence_number: 1,
        message_count: 1,
    };
    let mut pkt = [0_u8; 58];
    pkt[0..20].copy_from_slice(&mold.encode());
    pkt[20..22].copy_from_slice(&(itch_raw.len() as u16).to_be_bytes());
    pkt[22..58].copy_from_slice(&itch_raw);
    pkt
}

fn build_cme_sbe_packet() -> [u8; 32] {
    let mut pkt = [0_u8; 32];
    pkt[0..8].copy_from_slice(
        &SbeMessageHeader {
            block_length: 0,
            template_id: 46,
            schema_id: 1,
            version: 12,
        }
        .encode(),
    );
    pkt[8..12].copy_from_slice(
        &SbeGroupHeader {
            block_length: 20,
            num_in_group: 1,
        }
        .encode(),
    );
    pkt[12..32].copy_from_slice(
        &SbeBookLevelEntry {
            price: SbePriceNull9(5_800_250_000_000),
            entry_size: 25,
            number_of_orders: 4,
            price_level: 1,
            update_action: SbeMdUpdateAction::New,
            side: Side::Buy,
        }
        .encode(),
    );
    pkt
}

fn wire_codecs_bench(criterion: &mut Criterion) {
    let Ok(sym) = SymbolId::new("AAPL") else {
        return;
    };
    let udp_pkt = build_mold_itch_packet();
    let sbe_pkt = build_cme_sbe_packet();

    criterion.bench_function("wire_moldudp64_itch50_decode", |bencher| {
        bencher.iter(|| {
            let pkt = black_box(&udp_pkt);
            let mut mcur = MoldUdp64Cursor::new(pkt).ok()?;
            let (_, slice) = mcur.next_block().ok()??;
            let msg = ItchMessage::decode(slice).ok()?;
            black_box(msg.to_book_event(sym, 100, UnixNanos(1), UnixNanos(2)))
        });
    });

    criterion.bench_function("wire_cme_sbe_mdp3_decode", |bencher| {
        bencher.iter(|| {
            let pkt = black_box(&sbe_pkt);
            let _ = SbeMessageHeader::decode(pkt).ok()?;
            let mut gcur = SbeGroupCursor::new(&pkt[8..]).ok()?;
            let eb = gcur.next_entry_bytes()?;
            let entry = SbeBookLevelEntry::decode(eb).ok()?;
            black_box(entry.to_book_event(sym, 250_000_000, EventTimestamps::default()))
        });
    });
}

fn tick_to_trade_pipeline_bench(criterion: &mut Criterion) {
    let Ok(sym) = SymbolId::new("AAPL") else {
        return;
    };
    let Ok(mut l3) = L3SlabBook::with_capacity(
        sym,
        L3BookCapacity {
            max_resting_orders: 2048,
        },
    ) else {
        return;
    };
    let _ = l3.set_anchor_price(PriceTicks(18_500));
    let _ = l3.add_order(VenueOrderId(1), Side::Buy, PriceTicks(18_498), LotQty(300));
    let _ = l3.add_order(VenueOrderId(2), Side::Sell, PriceTicks(18_504), LotQty(300));

    let udp_pkt = build_mold_itch_packet();
    let mut fix_buf = [0_u8; 256];
    let gate = PreTradeRiskGate::new(PreTradeRiskLimits {
        max_order_qty: LotQty(1_000),
        max_position_qty: LotQty(5_000),
        price_collar_bps: Bps::from_whole_bps(100),
        max_drawdown_cash: 25_000.0,
    });
    let ks = KillSwitch::new();
    let pos = PositionTracker::default();
    let Ok(quoter) = AsQuoteEngine::new(AsQuoteParams {
        risk_aversion_gamma: 0.05,
        volatility_ticks_per_sqrt_sec: 1.2,
        intensity_kappa: 1.5,
        horizon_sec: 10.0,
        toxicity_multiplier: 1.0,
    }) else {
        return;
    };
    let Ok(mut kalman) = KalmanPairFilter::new(1.0, 1.0, 1e-4, 1e-2) else {
        return;
    };
    let Ok(mut hawkes) = HawkesIntensity::new(1.0, 0.35, 1.8) else {
        return;
    };

    let mut run_one_tick = |seq: u64| -> Option<usize> {
        // 1. Zero-copy MoldUDP64 + ITCH 5.0 decode
        let mut mcur = MoldUdp64Cursor::new(black_box(&udp_pkt)).ok()?;
        let (_, slice) = mcur.next_block().ok()??;
        let msg = ItchMessage::decode(slice).ok()?;
        let ev = msg.to_book_event(sym, 100, UnixNanos(seq * 1_000), UnixNanos(seq * 1_000))?;

        // 2. L3 OrderSlab book update + BBO extraction
        let dyn_id = VenueOrderId(10_000 + (seq & 511));
        if let BookEvent::AddOrder {
            side, price, qty, ..
        } = ev
        {
            let _ = l3.add_order(dyn_id, side, price, qty);
        }
        let bbo = l3.top_of_book()?;
        let _ = l3.delete_order(dyn_id);

        // 3. Microstructure signal + Avellaneda-Stoikov quote generation
        let _ = hawkes.on_arrival(UnixNanos(seq * 1_000));
        let _ = kalman.update(bbo.mid_ticks(), 18_500.0);
        let quotes = quoter.quote(bbo.mid_ticks(), 0.0);

        // 4. SEC Rule 15c3-5 pre-trade risk firewall
        let mask = gate.check_limit_order(
            &ks,
            &pos,
            &LimitOrderRiskInput {
                side: Side::Buy,
                qty: LotQty(100),
                limit_price: quotes.bid_ticks,
                reference_price: PriceTicks(18_501),
                intraday_drawdown_cash: 0.0,
            },
        );
        if !mask.is_pass() {
            return None;
        }

        // 5. Outbound stack FIX 4.4 NewOrderSingle formatting + Tag 10 checksum
        let session = FixSessionHeader {
            begin_string: b"FIX.4.4",
            sender_comp_id: b"STRX",
            target_comp_id: b"NSDQ",
            msg_seq_num: seq,
            sending_time_utc: b"20261222-14:30:00.000",
        };
        let nos = FixNewOrderSingle {
            cl_ord_id: ClientOrderId(seq),
            symbol: b"AAPL",
            side: Side::Buy,
            qty: LotQty(100),
            limit_price: Some((quotes.bid_ticks, 2)),
            tif: TimeInForce::Ioc,
        };
        encode_fix_new_order_single(&session, &nos, &mut fix_buf).ok()
    };

    let mut tick_seq = 1_u64;
    criterion.bench_function("tick_to_trade_itch_l3_hawkes_as_risk_fix", |bencher| {
        bencher.iter(|| {
            tick_seq = tick_seq.wrapping_add(1);
            black_box(run_one_tick(tick_seq))
        });
    });
}

struct BenchPassiveQuoter {
    venue: VenueId,
    symbol: SymbolId,
    quoter: AsQuoteEngine,
    last_bid: Option<PriceTicks>,
    last_ask: Option<PriceTicks>,
}

impl Strategy for BenchPassiveQuoter {
    fn on_book_top<C: StrategyContext>(&mut self, ctx: &mut C, _symbol: SymbolId, bbo: TopOfBook) {
        let quotes = self.quoter.quote(bbo.mid_ticks(), 0.0);
        let bid = quotes.bid_ticks.min(bbo.bid.price);
        let ask = quotes.ask_ticks.max(bbo.ask.price);
        if self.last_bid == Some(bid) && self.last_ask == Some(ask) {
            return;
        }
        ctx.submit_command(OrderCommand::CancelAll {
            symbol: Some(self.symbol),
        });
        let flags = OrderFlags {
            post_only: true,
            post_only_slide: true,
            display_qty: None,
        };
        ctx.submit_command(OrderCommand::Submit {
            venue: self.venue,
            symbol: self.symbol,
            side: Side::Buy,
            order_type: OrderType::Limit { limit_price: bid },
            qty: LotQty(20),
            tif: TimeInForce::Gtc,
            flags,
        });
        ctx.submit_command(OrderCommand::Submit {
            venue: self.venue,
            symbol: self.symbol,
            side: Side::Sell,
            order_type: OrderType::Limit { limit_price: ask },
            qty: LotQty(20),
            tif: TimeInForce::Gtc,
            flags,
        });
        self.last_bid = Some(bid);
        self.last_ask = Some(ask);
    }
}

fn execution_and_l3_replay_bench(criterion: &mut Criterion) {
    criterion.bench_function("almgren_chriss_closed_form_50_slices", |bencher| {
        bencher.iter(|| {
            black_box(almgren_chriss_inventory_schedule(
                black_box(50_000.0),
                black_box(1_800.0),
                black_box(50),
                black_box(0.025),
                black_box(2.5e-6),
                black_box(1.0e-5),
            ))
        });
    });

    let Ok(feed) = datasets::l3_equity_feed() else {
        return;
    };
    let venue = VenueId(1);
    let sym = feed.symbol();
    let tagged: Vec<MultiVenueFeedEvent> = feed
        .events()
        .iter()
        .cloned()
        .map(|event| MultiVenueFeedEvent { venue, event })
        .collect();
    let endpoint = VenueEndpointConfig::default();
    let Ok(quoter) = AsQuoteEngine::new(AsQuoteParams {
        risk_aversion_gamma: 0.02,
        volatility_ticks_per_sqrt_sec: 0.85,
        intensity_kappa: 1.8,
        horizon_sec: 1.0,
        toxicity_multiplier: 1.0,
    }) else {
        return;
    };

    criterion.bench_function("l3_closed_loop_reactive_sim_610_events", |bencher| {
        bencher.iter(|| {
            let mut sim = MultiVenueSimulator::new(UnixNanos(0), 42);
            let _ = sim.add_venue_book(venue, sym, endpoint);
            let mut strat = BenchPassiveQuoter {
                venue,
                symbol: sym,
                quoter,
                last_bid: None,
                last_ask: None,
            };
            black_box(sim.run_reactive(&mut strat, black_box(&tagged)))
        });
    });
}

criterion_group!(
    stratyx_e2e_benches,
    wire_codecs_bench,
    tick_to_trade_pipeline_bench,
    execution_and_l3_replay_bench
);
criterion_main!(stratyx_e2e_benches);
