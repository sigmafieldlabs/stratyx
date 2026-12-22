//! Alpaca Markets (US Equities, Options & Spot Crypto Paper/Live) public BYOK adapter (`AD02`).

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};
use stratyx_book::{BookEvent, TimeInForce};
use stratyx_core::{
    ClientOrderId, Error, EventTimestamps, LiquidityRole, LotQty, Result, Side, SymbolId,
    TickScale, UnixNanos, VenueId, VenueOrderId,
};
use stratyx_live::{
    ConnectionHealth, ExecutionGateway, LiveExecutionReport, MarketDataFeed, VenueCapabilities,
};
use stratyx_oms::{Order, OrderType};

use crate::AdapterEndpointConfig;
use crate::signing::build_alpaca_auth;
use crate::transport::WireTransport;

#[derive(Debug, Serialize)]
struct AlpacaOrderWire {
    symbol: String,
    qty: i64,
    side: &'static str,
    #[serde(rename = "type")]
    order_type: &'static str,
    time_in_force: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    limit_price: Option<String>,
    client_order_id: String,
}

#[derive(Debug, Deserialize)]
struct AlpacaQuoteMsg {
    #[serde(rename = "T")]
    msg_type: String,
    #[serde(rename = "S", default)]
    symbol: String,
    #[serde(default)]
    bp: f64,
    #[serde(default)]
    bs: i64,
    #[serde(default)]
    ap: f64,
    #[serde(rename = "as", default)]
    ask_size: i64,
    #[serde(default)]
    p: f64,
    #[serde(default)]
    s: i64,
    #[serde(default)]
    t_ns: u64,
}

#[derive(Debug, Deserialize)]
struct AlpacaTradeUpdateMsg {
    event: String,
    client_order_id: u64,
    venue_order_id: u64,
    #[serde(default)]
    symbol: String,
    #[serde(default)]
    side: String,
    #[serde(default)]
    filled_qty: i64,
    #[serde(default)]
    filled_avg_price: f64,
    #[serde(default)]
    timestamp_ns: u64,
}

/// Public BYOK Alpaca Markets market-data & order-execution adapter (`AD02`).
#[derive(Debug)]
pub struct AlpacaAdapter<T: WireTransport> {
    config: AdapterEndpointConfig,
    transport: T,
    tick_scale: TickScale,
    pending_events: VecDeque<BookEvent>,
}

impl<T: WireTransport> AlpacaAdapter<T> {
    /// Creates an [`AlpacaAdapter`] with fixed-point `tick_scale` (e.g., `2` for `$0.01` ticks).
    #[must_use]
    pub fn new(config: AdapterEndpointConfig, transport: T, tick_scale: TickScale) -> Self {
        Self {
            config,
            transport,
            tick_scale,
            pending_events: VecDeque::new(),
        }
    }

    /// Transmits an Alpaca v2 WebSocket authentication frame (`{"action":"auth","key":...}`).
    ///
    /// # Errors
    ///
    /// Propagates key validation or wire transmission errors.
    pub fn authenticate_session(&mut self, api_key: &str, api_secret: &str) -> Result<()> {
        let (_headers, ws_frame) = build_alpaca_auth(api_key, api_secret);
        self.transport.send_text(&ws_frame)
    }

    /// Bound endpoint configuration.
    #[must_use]
    pub const fn endpoint_config(&self) -> &AdapterEndpointConfig {
        &self.config
    }

    /// Mutable access to wire transport.
    pub fn transport_mut(&mut self) -> &mut T {
        &mut self.transport
    }
}

impl<T: WireTransport> MarketDataFeed for AlpacaAdapter<T> {
    fn health(&self) -> ConnectionHealth {
        if self.transport.is_connected() {
            ConnectionHealth::Healthy
        } else {
            ConnectionHealth::Disconnected
        }
    }

    fn subscribe_book(&mut self, symbol: SymbolId) -> Result<()> {
        let sub = format!(
            "{{\"action\":\"subscribe\",\"quotes\":[\"{symbol}\"],\"trades\":[\"{symbol}\"]}}"
        );
        self.transport.send_text(&sub)
    }

    fn poll_next_event(&mut self) -> Result<Option<BookEvent>> {
        if let Some(ev) = self.pending_events.pop_front() {
            return Ok(Some(ev));
        }
        let Some(raw) = self.transport.recv_text()? else {
            return Ok(None);
        };
        let parsed: AlpacaQuoteMsg =
            serde_json::from_str(&raw).map_err(|e| Error::ProtocolDecode {
                protocol: "ALPACA_WS",
                reason: e.to_string(),
            })?;
        let ts = UnixNanos(parsed.t_ns);
        let timestamps = EventTimestamps {
            ts_event: ts,
            ts_wire: ts,
            ts_local: ts,
        };
        if parsed.msg_type == "t" && parsed.p > 0.0 && parsed.s > 0 {
            let sym = SymbolId::new(&parsed.symbol)?;
            return Ok(Some(BookEvent::ExecuteOrder {
                symbol: sym,
                maker_order_id: VenueOrderId(0),
                aggressor_side: Side::Buy,
                price: self.tick_scale.price_f64_to_ticks_nearest(parsed.p)?,
                qty: LotQty(parsed.s),
                timestamps,
            }));
        }
        if parsed.msg_type != "q" {
            return Ok(None);
        }
        let sym = SymbolId::new(&parsed.symbol)?;
        if parsed.ap > 0.0 {
            let ask_px = self.tick_scale.price_f64_to_ticks_nearest(parsed.ap)?;
            self.pending_events.push_back(BookEvent::UpdateLevel {
                symbol: sym,
                side: Side::Sell,
                price: ask_px,
                total_qty: LotQty(parsed.ask_size.max(0)),
                order_count: u32::from(parsed.ask_size > 0),
                timestamps,
            });
        }
        let px = self.tick_scale.price_f64_to_ticks_nearest(parsed.bp)?;
        Ok(Some(BookEvent::UpdateLevel {
            symbol: sym,
            side: Side::Buy,
            price: px,
            total_qty: LotQty(parsed.bs.max(0)),
            order_count: u32::from(parsed.bs > 0),
            timestamps,
        }))
    }
}

impl<T: WireTransport> ExecutionGateway for AlpacaAdapter<T> {
    fn capabilities(&self) -> VenueCapabilities {
        VenueCapabilities {
            venue_id: VenueId(102),
            supports_amend: true,
            supports_multi_leg_options: true,
            supports_cancel_on_disconnect: false,
            supports_post_only: false,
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
        let (ord_type, limit_px) = match order.order_type {
            OrderType::Market => ("market", None),
            OrderType::MidpointPeg { limit_cap: None } => ("market", None),
            OrderType::Limit { limit_price }
            | OrderType::MidpointPeg {
                limit_cap: Some(limit_price),
            } => (
                "limit",
                Some(format!(
                    "{:.prec$}",
                    self.tick_scale.ticks_to_price_f64(limit_price),
                    prec = self.tick_scale.decimals() as usize
                )),
            ),
        };
        let tif = match order.tif {
            TimeInForce::Day => "day",
            TimeInForce::Gtc | TimeInForce::Gtd { .. } => "gtc",
            TimeInForce::Ioc => "ioc",
            TimeInForce::Fok => "fok",
        };
        let payload = AlpacaOrderWire {
            symbol: order.symbol.to_string(),
            qty: order.original_qty.0,
            side: match order.side {
                Side::Buy => "buy",
                Side::Sell => "sell",
            },
            order_type: ord_type,
            time_in_force: tif,
            limit_price: limit_px,
            client_order_id: order.client_order_id.0.to_string(),
        };
        let json = serde_json::to_string(&payload)
            .map_err(|e| Error::invalid("alpaca.json", e.to_string()))?;
        self.transport.send_text(&json)?;
        Ok(None)
    }

    fn cancel_order(&mut self, client_order_id: ClientOrderId) -> Result<()> {
        let frame = format!(
            "{{\"action\":\"cancel\",\"client_order_id\":\"{}\"}}",
            client_order_id.0
        );
        self.transport.send_text(&frame)
    }

    fn poll_execution_report(&mut self) -> Result<Option<LiveExecutionReport>> {
        let Some(raw) = self.transport.recv_text()? else {
            return Ok(None);
        };
        let upd: AlpacaTradeUpdateMsg =
            serde_json::from_str(&raw).map_err(|e| Error::ProtocolDecode {
                protocol: "ALPACA_TRADE_UPDATES",
                reason: e.to_string(),
            })?;
        let cid = ClientOrderId(upd.client_order_id);
        let vid = VenueOrderId(upd.venue_order_id);
        let ts = UnixNanos(upd.timestamp_ns);
        match upd.event.as_str() {
            "new" | "accepted" => Ok(Some(LiveExecutionReport::Accepted {
                client_order_id: cid,
                venue_order_id: vid,
                timestamp_ns: ts,
            })),
            "fill" | "partial_fill" => {
                let sym = SymbolId::new(&upd.symbol)?;
                let side = if upd.side.eq_ignore_ascii_case("sell") {
                    Side::Sell
                } else {
                    Side::Buy
                };
                let px = self
                    .tick_scale
                    .price_f64_to_ticks_nearest(upd.filled_avg_price)?;
                Ok(Some(LiveExecutionReport::Filled {
                    client_order_id: cid,
                    venue_order_id: vid,
                    symbol: sym,
                    side,
                    fill_price: px,
                    fill_qty: LotQty(upd.filled_qty),
                    role: LiquidityRole::Taker,
                    timestamp_ns: ts,
                }))
            }
            "canceled" => Ok(Some(LiveExecutionReport::Canceled {
                client_order_id: cid,
                timestamp_ns: ts,
            })),
            _ => Ok(None),
        }
    }
}
