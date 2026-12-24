use stratyx::book::{OrderFlags, SelfTradePrevention};
use stratyx::core::EventTimestamps;
use stratyx::live::{
    LiveSessionConfig, LiveStrategySession, PaperVenueGateway, TradingState,
};
use stratyx::oms::LotAccountingMethod;
use stratyx::prelude::*;

struct TouchTakerStrategy {
    bars_observed: usize,
}

impl EngineStrategy for TouchTakerStrategy {
    fn on_book_top<C: StrategyContext>(
        &mut self,
        ctx: &mut C,
        symbol: SymbolId,
        bbo: TopOfBook,
    ) {
        if ctx.position_lots(symbol).0 < 8 {
            ctx.submit_command(OrderCommand::Submit {
                venue: VenueId(201),
                symbol,
                side: Side::Buy,
                order_type: OrderType::Limit {
                    limit_price: bbo.ask.price,
                },
                qty: LotQty(4),
                tif: TimeInForce::Gtc,
                flags: OrderFlags::default(),
            });
        }
    }

    fn on_bar<C: StrategyContext>(&mut self, _ctx: &mut C, _bar: &Bar) {
        self.bars_observed += 1;
    }
}

fn main() -> Result<()> {
    let sym = SymbolId::new("AAPL")?;
    let ts = EventTimestamps {
        ts_event: UnixNanos(1_000),
        ts_wire: UnixNanos(1_000),
        ts_local: UnixNanos(1_000),
    };
    let mut feed = PaperVenueGateway::new(
        VenueId(201),
        sym,
        MatchingAlgorithm::PriceTimeFifo,
    )?;
    let mut exec = PaperVenueGateway::new(
        VenueId(201),
        sym,
        MatchingAlgorithm::PriceTimeFifo,
    )?;
    for gw in [&mut feed, &mut exec] {
        gw.push_market_event(
            BookEvent::AddOrder {
                symbol: sym,
                order_id: VenueOrderId(1),
                side: Side::Buy,
                price: PriceTicks(18_500),
                qty: LotQty(50),
                timestamps: ts,
            },
            UnixNanos(1_000),
        )?;
        gw.push_market_event(
            BookEvent::AddOrder {
                symbol: sym,
                order_id: VenueOrderId(2),
                side: Side::Sell,
                price: PriceTicks(18_504),
                qty: LotQty(50),
                timestamps: ts,
            },
            UnixNanos(1_000),
        )?;
    }

    let cfg = LiveSessionConfig {
        initial_cash: 250_000.0,
        lot_method: LotAccountingMethod::Fifo,
        tick_scale: TickScale::standard_decimals(2)?,
        risk_limits: PreTradeRiskLimits {
            max_order_qty: LotQty(50),
            max_position_qty: LotQty(200),
            price_collar_bps: Bps::from_whole_bps(200),
            max_drawdown_cash: 25_000.0,
        },
        max_otr: 20.0,
        otr_grace_orders: 10,
        loop_window_ns: 1_000_000,
        max_identical_orders_in_window: 3,
        rate_limit_burst: 50.0,
        rate_limit_per_sec: 100.0,
    };

    let mut session = LiveStrategySession::new(
        StrategyId(7),
        AccountId(1),
        TouchTakerStrategy { bars_observed: 0 },
        feed,
        exec,
        cfg,
        UnixNanos(0),
    )?
    .with_bar_spec(BarSpec::Tick { trades_per_bar: 1 });

    let seed_pos = [(sym, Side::Buy, 5.0, 184.80)];
    session
        .runner_mut()
        .reconcile_startup_positions(&seed_pos, UnixNanos(500))?;
    session.start(&[sym], UnixNanos(600))?;
    let r1 = session.step_once(UnixNanos(2_000))?;
    let r2 = session.step_once(UnixNanos(3_000))?;
    let snap = session.telemetry_snapshot(UnixNanos(3_500));
    println!(
        "Session active: dispatched={} fills={} pos_lots={} equity=${:.2}",
        r1.orders_dispatched,
        r2.execution_reports_processed,
        snap.positions_lots.get("AAPL").copied().unwrap_or(0),
        snap.net_equity,
    );

    session
        .runner_mut()
        .set_trading_state(TradingState::ReduceOnly, UnixNanos(4_000));
    let mk_ord = |cid: u64, side: Side, qty: i64| Order {
        client_order_id: ClientOrderId(cid),
        venue_order_id: None,
        strategy_id: StrategyId(7),
        account_id: AccountId(1),
        venue_id: VenueId(201),
        symbol: sym,
        side,
        order_type: OrderType::Limit {
            limit_price: PriceTicks(18_500),
        },
        tif: TimeInForce::Gtc,
        flags: OrderFlags::default(),
        stp: SelfTradePrevention::CancelNewest,
        original_qty: LotQty(qty),
        filled_qty: LotQty::ZERO,
        state: OrderState::New,
        created_ns: UnixNanos(4_100),
    };
    let add_blocked = session
        .runner_mut()
        .submit_risk_checked_order(
            mk_ord(90, Side::Buy, 2),
            None,
            PriceTicks(18_502),
            0.0,
            UnixNanos(4_100),
        )
        .is_err();
    let reduce_ok = session
        .runner_mut()
        .submit_risk_checked_order(
            mk_ord(91, Side::Sell, 3),
            None,
            PriceTicks(18_502),
            0.0,
            UnixNanos(4_200),
        )
        .is_ok();
    let canceled = session.emergency_kill_and_stop(UnixNanos(5_000))?;
    let end_snap = session.telemetry_snapshot(UnixNanos(5_100));
    println!(
        "ReduceOnly & Kill: add_blocked={add_blocked} reduce_ok={reduce_ok} \
         cod_canceled={canceled} kill_tripped={}",
        end_snap.kill_switch_tripped,
    );
    Ok(())
}
