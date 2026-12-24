use stratyx::book::{OrderFlags, SelfTradePrevention};
use stratyx::live::{LiveEngineRunner, LiveSessionConfig, PaperVenueGateway};
use stratyx::oms::LotAccountingMethod;
use stratyx::prelude::*;

fn main() -> Result<()> {
    let sym = SymbolId::new("AAPL")?;
    let feed = PaperVenueGateway::new(
        VenueId(201),
        sym,
        MatchingAlgorithm::PriceTimeFifo,
    )?;
    let exec = PaperVenueGateway::new(
        VenueId(201),
        sym,
        MatchingAlgorithm::PriceTimeFifo,
    )?;
    let cfg = LiveSessionConfig {
        initial_cash: 250_000.0,
        lot_method: LotAccountingMethod::Fifo,
        tick_scale: TickScale::standard_decimals(2)?,
        risk_limits: PreTradeRiskLimits {
            max_order_qty: LotQty(50),
            max_position_qty: LotQty(80),
            price_collar_bps: Bps::from_whole_bps(100),
            max_drawdown_cash: 10_000.0,
        },
        max_otr: 3.0,
        otr_grace_orders: 3,
        loop_window_ns: 5_000_000,
        max_identical_orders_in_window: 2,
        rate_limit_burst: 50.0,
        rate_limit_per_sec: 100.0,
    };
    let mut runner = LiveEngineRunner::new(feed, exec, cfg, UnixNanos(0))?;
    let mk_ord = |cid: u64, px: i64, qty: i64| Order {
        client_order_id: ClientOrderId(cid),
        venue_order_id: None,
        strategy_id: StrategyId(1),
        account_id: AccountId(1),
        venue_id: VenueId(201),
        symbol: sym,
        side: Side::Buy,
        order_type: OrderType::Limit {
            limit_price: PriceTicks(px),
        },
        tif: TimeInForce::Gtc,
        flags: OrderFlags::default(),
        stp: SelfTradePrevention::CancelNewest,
        original_qty: LotQty(qty),
        filled_qty: LotQty::ZERO,
        state: OrderState::New,
        created_ns: UnixNanos(1_000),
    };

    // 1. Approved passive order (45 lots <= 50 clip cap, within 100 bps collar)
    let ok1 = runner
        .submit_risk_checked_order(
            mk_ord(1, 18_500, 45),
            None,
            PriceTicks(18_500),
            0.0,
            UnixNanos(1_000),
        )
        .is_ok();

    // 2. Simultaneous clip-size (60 > 50) and fat-finger collar breach
    let clip_collar_err = runner
        .submit_risk_checked_order(
            mk_ord(2, 19_000, 60),
            None,
            PriceTicks(18_500),
            0.0,
            UnixNanos(1_100),
        )
        .err()
        .map_or_else(String::new, |e| e.to_string());

    // 3. Worst-case open + settled position breach (45 open + 40 new = 85 > 80)
    let pos_breach = runner
        .submit_risk_checked_order(
            mk_ord(3, 18_500, 40),
            None,
            PriceTicks(18_500),
            0.0,
            UnixNanos(1_200),
        )
        .is_err();

    // 4. DuplicateLoopGuard trips KillSwitch on 3rd identical order in 5ms
    let _ = runner.submit_risk_checked_order(
        mk_ord(4, 18_490, 10),
        None,
        PriceTicks(18_500),
        0.0,
        UnixNanos(2_000),
    )?;
    let _ = runner.submit_risk_checked_order(
        mk_ord(5, 18_490, 10),
        None,
        PriceTicks(18_500),
        0.0,
        UnixNanos(2_100),
    )?;
    let loop_tripped = runner
        .submit_risk_checked_order(
            mk_ord(6, 18_490, 10),
            None,
            PriceTicks(18_500),
            0.0,
            UnixNanos(2_200),
        )
        .is_err();

    println!(
        "Firewall checks: pass={ok1} pos_breach={pos_breach} \
         loop_tripped={loop_tripped} kill_switch={}",
        runner.kill_switch().is_tripped(),
    );
    println!("Multi-bit 15c3-5 rejection: {clip_collar_err}");
    println!(
        "Audit ticks={} journal_bytes={}",
        runner.audit_stream().len(),
        runner.journal_bytes().len(),
    );
    Ok(())
}
