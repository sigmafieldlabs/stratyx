use stratyx::book::{OrderFlags, SelfTradePrevention};
use stratyx::live::{
    AdapterEndpointConfig, ExecutionGateway, FixExecutionAdapter,
    LiveEngineRunner, LiveSessionConfig, LoopbackWireTransport,
    PaperVenueGateway,
};
use stratyx::oms::LotAccountingMethod;
use stratyx::prelude::*;

fn main() -> Result<()> {
    let sym = SymbolId::new("AAPL")?;
    let scale = TickScale::standard_decimals(2)?;
    let endpoint =
        AdapterEndpointConfig::paper("fix-dma-01", "tcp://127.0.0.1:9878");
    let mut fix = FixExecutionAdapter::new(
        endpoint,
        LoopbackWireTransport::connected(),
        "FIX.4.4",
        "STRATYX_DMA",
        "VENUE_GW",
        scale,
    );

    fix.send_logon(30, true)?;
    let logon_ack = b"8=FIX.4.4\x0135=A\x0134=1\x0110=000\x01";
    fix.transport_mut().push_inbound_bytes(logon_ack.to_vec());
    let _ = fix.poll_execution_report()?;
    let after_logon = fix.session_state();

    // Inbound seq=4 (expecting 2) triggers ResendRequest (35=2) recovery
    let gap_hb = b"8=FIX.4.4\x0135=0\x0134=4\x0110=000\x01";
    fix.transport_mut().push_inbound_bytes(gap_hb.to_vec());
    let _ = fix.poll_execution_report()?;
    let during_gap = fix.session_state();

    // SequenceReset-GapFill (35=4, 123=Y, 36=5) restores Active state
    fix.transport_mut().push_inbound_bytes(
        b"8=FIX.4.4\x0135=4\x01123=Y\x0136=5\x0110=000\x01".to_vec(),
    );
    let _ = fix.poll_execution_report()?;
    println!(
        "FIX 4.4 session: logon={after_logon:?} gap={during_gap:?} \
         recovered={:?} next_in_seq={}",
        fix.session_state(),
        fix.expected_inbound_seq(),
    );

    let feed = PaperVenueGateway::new(
        VenueId(401),
        sym,
        MatchingAlgorithm::PriceTimeFifo,
    )?;
    let cfg = LiveSessionConfig {
        initial_cash: 500_000.0,
        lot_method: LotAccountingMethod::Fifo,
        tick_scale: scale,
        risk_limits: PreTradeRiskLimits {
            max_order_qty: LotQty(200),
            max_position_qty: LotQty(1_000),
            price_collar_bps: Bps::from_whole_bps(150),
            max_drawdown_cash: 50_000.0,
        },
        max_otr: 20.0,
        otr_grace_orders: 10,
        loop_window_ns: 1_000_000,
        max_identical_orders_in_window: 3,
        rate_limit_burst: 50.0,
        rate_limit_per_sec: 100.0,
    };
    let mut runner = LiveEngineRunner::new(feed, fix, cfg, UnixNanos(0))?;
    let order = Order {
        client_order_id: ClientOrderId(701),
        venue_order_id: None,
        strategy_id: StrategyId(1),
        account_id: AccountId(1),
        venue_id: VenueId(401),
        symbol: sym,
        side: Side::Buy,
        order_type: OrderType::Limit {
            limit_price: PriceTicks(18_500),
        },
        tif: TimeInForce::Gtc,
        flags: OrderFlags::default(),
        stp: SelfTradePrevention::CancelNewest,
        original_qty: LotQty(20),
        filled_qty: LotQty::ZERO,
        state: OrderState::New,
        created_ns: UnixNanos(1_000),
    };
    let _ = runner.submit_risk_checked_order(
        order,
        None,
        PriceTicks(18_502),
        0.0,
        UnixNanos(1_000),
    )?;
    runner.gateway_mut().amend_order(
        ClientOrderId(701),
        ClientOrderId(702),
        PriceTicks(18_504),
        LotQty(20),
    )?;

    let outbound_frames = runner
        .gateway_mut()
        .transport_mut()
        .drain_outbound_bytes()
        .len();
    runner.gateway_mut().transport_mut().push_inbound_bytes(
        concat!(
            "8=FIX.4.4\x0135=8\x0134=5\x0111=702\x0137=9901\x01",
            "39=2\x0155=AAPL\x0154=1\x0131=185.04\x0132=20\x0110=000\x01"
        )
        .as_bytes()
        .to_vec(),
    );
    let step = runner.step_once(UnixNanos(2_000))?;
    runner.gateway_mut().send_logout(Some("EOD"))?;
    println!(
        "FIX execution: outbound_frames={outbound_frames} \
         reconciled_fills={} cash=${:.2} state={:?}",
        step.execution_reports.len(),
        runner.ledger().cash_balance(),
        runner.gateway_mut().session_state(),
    );
    Ok(())
}
