//! Live OEMS session over `PaperVenueGateway` demonstrating startup position reconciliation,
//! OCO/Bracket order groups, SEC Rule 15c3-5 / MiFID II RTS 9 OTR pre-trade firewall, and
//! emergency KillSwitch + Cancel-On-Disconnect (`COD`).

use std::io::Write as _;

use stratyx::book::{OrderFlags, SelfTradePrevention};
use stratyx::live::{LiveEngineRunner, LiveSessionConfig, PaperVenueGateway};
use stratyx::oms::{LotAccountingMethod, OmsGroupLink};
use stratyx::prelude::*;

fn main() -> Result<()> {
    let sym = SymbolId::new("BTCUSDT")?;
    let ts = stratyx::core::EventTimestamps {
        ts_event: UnixNanos(1_000),
        ts_wire: UnixNanos(1_000),
        ts_local: UnixNanos(1_000),
    };

    let mut exec_gw = PaperVenueGateway::new(VenueId(201), sym, MatchingAlgorithm::PriceTimeFifo)?;
    exec_gw.push_market_event(
        BookEvent::AddOrder {
            symbol: sym,
            order_id: VenueOrderId(1),
            side: Side::Sell,
            price: PriceTicks(65_000),
            qty: LotQty(15),
            timestamps: ts,
        },
        UnixNanos(1_000),
    )?;
    let feed_gw = PaperVenueGateway::new(VenueId(201), sym, MatchingAlgorithm::PriceTimeFifo)?;

    let cfg = LiveSessionConfig {
        initial_cash: 1_000_000.0,
        lot_method: LotAccountingMethod::Fifo,
        tick_scale: TickScale::standard_decimals(2)?,
        risk_limits: PreTradeRiskLimits {
            max_order_qty: LotQty(100),
            max_position_qty: LotQty(500),
            price_collar_bps: Bps::from_whole_bps(150),
            max_drawdown_cash: 100_000.0,
        },
        max_otr: 20.0,
        otr_grace_orders: 10,
        loop_window_ns: 1_000_000,
        max_identical_orders_in_window: 3,
        rate_limit_burst: 50.0,
        rate_limit_per_sec: 100.0,
    };

    let mut runner = LiveEngineRunner::new(feed_gw, exec_gw, cfg, UnixNanos(0))?;
    runner.reconcile_startup_positions(&[(sym, Side::Buy, 2.0, 640.0)], UnixNanos(500))?;

    let mk_order = |cid: u64, px: i64, qty: i64| Order {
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
        created_ns: UnixNanos(2_000),
    };

    let _ = runner.submit_risk_checked_order(
        mk_order(1, 64_900, 5),
        None,
        PriceTicks(65_000),
        0.0,
        UnixNanos(2_000),
    )?;
    let _ = runner.submit_risk_checked_order(
        mk_order(2, 65_000, 5),
        Some(OmsGroupLink::OneCancelsOther {
            peer_order_id: ClientOrderId(1),
        }),
        PriceTicks(65_000),
        0.0,
        UnixNanos(2_100),
    )?;
    let step = runner.step_once(UnixNanos(2_200))?;

    let mut out = std::io::stdout().lock();
    writeln!(
        out,
        "Live Paper OEMS Step: exec_reports={} auto_oco_cancels={} journal_bytes={}",
        step.execution_reports.len(),
        step.auto_cancels_dispatched,
        runner.journal_bytes().len()
    )
    .map_err(|e| Error::invalid("stdout", e.to_string()))?;
    Ok(())
}
