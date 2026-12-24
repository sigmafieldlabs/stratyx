use std::collections::BTreeSet;

use stratyx::book::{OrderFlags, SelfTradePrevention};
use stratyx::core::EventTimestamps;
use stratyx::live::{
    ConnectionHealth, ExecutionGateway, LiveEngineRunner, LiveExecutionReport,
    LiveSessionConfig, LoopbackWireTransport, MarketDataFeed,
    VenueCapabilities, WireTransport,
};
use stratyx::oms::LotAccountingMethod;
use stratyx::prelude::*;

struct CustomWireFeed<T: WireTransport> {
    transport: T,
}

impl<T: WireTransport> MarketDataFeed for CustomWireFeed<T> {
    fn health(&self) -> ConnectionHealth {
        if self.transport.is_connected() {
            ConnectionHealth::Healthy
        } else {
            ConnectionHealth::Disconnected
        }
    }

    fn subscribe_book(&mut self, symbol: SymbolId) -> Result<()> {
        self.transport.send_text(&format!("SUB|{symbol}"))
    }

    fn poll_next_event(&mut self) -> Result<Option<BookEvent>> {
        let Some(frame) = self.transport.recv_text()? else {
            return Ok(None);
        };
        let parts: Vec<&str> = frame.split('|').collect();
        if parts.len() == 6 && parts[0] == "ADD" {
            let sym = SymbolId::new(parts[1])?;
            let oid = parts[2].parse::<u64>().unwrap_or(1);
            let side = if parts[3] == "Sell" {
                Side::Sell
            } else {
                Side::Buy
            };
            let px = parts[4].parse::<i64>().unwrap_or(10_000);
            let qty = parts[5].parse::<i64>().unwrap_or(1);
            let ts = EventTimestamps {
                ts_event: UnixNanos(1_000),
                ts_wire: UnixNanos(1_000),
                ts_local: UnixNanos(1_000),
            };
            return Ok(Some(BookEvent::AddOrder {
                symbol: sym,
                order_id: VenueOrderId(oid),
                side,
                price: PriceTicks(px),
                qty: LotQty(qty),
                timestamps: ts,
            }));
        }
        Ok(None)
    }
}

struct CustomWireGateway<T: WireTransport> {
    venue_id: VenueId,
    transport: T,
    working: BTreeSet<ClientOrderId>,
}

impl<T: WireTransport> ExecutionGateway for CustomWireGateway<T> {
    fn capabilities(&self) -> VenueCapabilities {
        VenueCapabilities {
            venue_id: self.venue_id,
            supports_amend: false,
            supports_multi_leg_options: false,
            supports_cancel_on_disconnect: true,
            supports_post_only: true,
        }
    }

    fn health(&self) -> ConnectionHealth {
        if self.transport.is_connected() {
            ConnectionHealth::Healthy
        } else {
            ConnectionHealth::Disconnected
        }
    }

    fn submit_order(&mut self, order: &Order) -> Result<Option<VenueOrderId>> {
        let px = match order.order_type {
            OrderType::Limit { limit_price } => limit_price.0,
            _ => 0,
        };
        let msg = format!(
            "NEW|{}|{}|{:?}|{}|{}",
            order.client_order_id.0,
            order.symbol,
            order.side,
            px,
            order.original_qty.0,
        );
        self.transport.send_text(&msg)?;
        self.working.insert(order.client_order_id);
        Ok(None)
    }

    fn cancel_order(&mut self, client_order_id: ClientOrderId) -> Result<()> {
        self.working.remove(&client_order_id);
        self.transport
            .send_text(&format!("CANCEL|{}", client_order_id.0))
    }

    fn poll_execution_report(&mut self) -> Result<Option<LiveExecutionReport>> {
        let Some(frame) = self.transport.recv_text()? else {
            return Ok(None);
        };
        let parts: Vec<&str> = frame.split('|').collect();
        if parts.len() == 6 && parts[0] == "FILL" {
            let cid = ClientOrderId(parts[1].parse().unwrap_or(0));
            let vid = VenueOrderId(parts[2].parse().unwrap_or(0));
            let sym = SymbolId::new(parts[3])?;
            let px = PriceTicks(parts[4].parse().unwrap_or(0));
            let qty = LotQty(parts[5].parse().unwrap_or(0));
            self.working.remove(&cid);
            return Ok(Some(LiveExecutionReport::Filled {
                client_order_id: cid,
                venue_order_id: vid,
                symbol: sym,
                side: Side::Buy,
                fill_price: px,
                fill_qty: qty,
                role: LiquidityRole::Maker,
                timestamp_ns: UnixNanos(2_000),
            }));
        }
        Ok(None)
    }

    fn cancel_all_on_disconnect(&mut self) -> Result<usize> {
        let active: Vec<ClientOrderId> = self.working.iter().copied().collect();
        let count = active.len();
        for cid in active {
            self.cancel_order(cid)?;
        }
        Ok(count)
    }
}

fn main() -> Result<()> {
    let sym = SymbolId::new("AAPL")?;
    let mut feed_tx = LoopbackWireTransport::connected();
    feed_tx.push_inbound_text("ADD|AAPL|1|Sell|18505|25");
    let feed = CustomWireFeed { transport: feed_tx };

    let mut gw_tx = LoopbackWireTransport::connected();
    gw_tx.push_inbound_text("FILL|1|8001|AAPL|18500|10");
    let gw = CustomWireGateway {
        venue_id: VenueId(77),
        transport: gw_tx,
        working: BTreeSet::new(),
    };

    let cfg = LiveSessionConfig {
        initial_cash: 100_000.0,
        lot_method: LotAccountingMethod::Fifo,
        tick_scale: TickScale::standard_decimals(2)?,
        risk_limits: PreTradeRiskLimits {
            max_order_qty: LotQty(100),
            max_position_qty: LotQty(500),
            price_collar_bps: Bps::from_whole_bps(150),
            max_drawdown_cash: 25_000.0,
        },
        max_otr: 20.0,
        otr_grace_orders: 10,
        loop_window_ns: 1_000_000,
        max_identical_orders_in_window: 3,
        rate_limit_burst: 50.0,
        rate_limit_per_sec: 100.0,
    };

    let mut runner = LiveEngineRunner::new(feed, gw, cfg, UnixNanos(0))?;
    runner.feed_mut().subscribe_book(sym)?;
    let mk_ord = |cid: u64, px: i64| Order {
        client_order_id: ClientOrderId(cid),
        venue_order_id: None,
        strategy_id: StrategyId(1),
        account_id: AccountId(1),
        venue_id: VenueId(77),
        symbol: sym,
        side: Side::Buy,
        order_type: OrderType::Limit {
            limit_price: PriceTicks(px),
        },
        tif: TimeInForce::Gtc,
        flags: OrderFlags::default(),
        stp: SelfTradePrevention::CancelNewest,
        original_qty: LotQty(10),
        filled_qty: LotQty::ZERO,
        state: OrderState::New,
        created_ns: UnixNanos(1_500),
    };
    let _ = runner.submit_risk_checked_order(
        mk_ord(1, 18_500),
        None,
        PriceTicks(18_502),
        0.0,
        UnixNanos(1_500),
    )?;
    let _ = runner.submit_risk_checked_order(
        mk_ord(2, 18_495),
        None,
        PriceTicks(18_502),
        0.0,
        UnixNanos(1_600),
    )?;
    let step = runner.step_once(UnixNanos(2_000))?;
    let cod = runner.trigger_kill_switch_and_cod()?;
    let wire_sent = runner.gateway_mut().transport.drain_outbound_text();
    println!(
        "Custom adapter: mkt_events={} fills={} pos={} cod_cancels={cod}",
        step.market_events.len(),
        step.execution_reports.len(),
        runner.ledger().net_position(sym),
    );
    println!("Outbound wire frames: {}", wire_sent.join(" ; "));
    Ok(())
}
