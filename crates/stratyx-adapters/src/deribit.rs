//! Deribit (Crypto Options, Multi-Leg Combos, Perpetuals & `Mass-Quote Protection` JSON-RPC 2.0)
//! public BYOK adapter (`AD05`).

use std::collections::VecDeque;

use serde::Deserialize;
use stratyx_book::BookEvent;
use stratyx_core::{
    ClientOrderId, Error, EventTimestamps, LiquidityRole, LotQty, PriceTicks, Result, Side,
    SymbolId, TickScale, UnixNanos, VenueId, VenueOrderId,
};
use stratyx_live::{
    ConnectionHealth, ExecutionGateway, LiveExecutionReport, MarketDataFeed, VenueCapabilities,
};
use stratyx_oms::{Order, OrderType};

use crate::AdapterEndpointConfig;
use crate::transport::WireTransport;

/// Single option/perp quote entry inside a Deribit `private/mass_quote` batch.
#[derive(Debug, Clone, Copy)]
pub struct DeribitMassQuoteItem {
    /// Instrument symbol (`<= 8` ASCII code or alias).
    pub symbol: SymbolId,
    /// Quote side.
    pub side: Side,
    /// Quote limit price in ticks.
    pub price: PriceTicks,
    /// Quote size in lots.
    pub qty: LotQty,
}

#[derive(Debug, Deserialize)]
struct DeribitBookNotification {
    method: String,
    params: DeribitBookParams,
}

#[derive(Debug, Deserialize)]
struct DeribitBookParams {
    data: DeribitBookData,
}

#[derive(Debug, Deserialize)]
struct DeribitBookData {
    instrument_name: String,
    timestamp: u64,
    #[serde(default)]
    bids: Vec<[serde_json::Value; 3]>,
    #[serde(default)]
    asks: Vec<[serde_json::Value; 3]>,
}

#[derive(Debug, Deserialize)]
struct DeribitOrderUpdate {
    order_state: String,
    label: String,
    order_id: u64,
    instrument_name: String,
    direction: String,
    #[serde(default)]
    filled_amount: i64,
    #[serde(default)]
    average_price: f64,
    #[serde(default)]
    last_update_timestamp: u64,
}

/// Public BYOK Deribit JSON-RPC 2.0 options & perpetuals connector (`AD05`).
#[derive(Debug)]
pub struct DeribitAdapter<T: WireTransport> {
    config: AdapterEndpointConfig,
    transport: T,
    tick_scale: TickScale,
    rpc_id: u64,
    pending_events: VecDeque<BookEvent>,
}

impl<T: WireTransport> DeribitAdapter<T> {
    /// Creates a [`DeribitAdapter`].
    #[must_use]
    pub fn new(config: AdapterEndpointConfig, transport: T, tick_scale: TickScale) -> Self {
        Self {
            config,
            transport,
            tick_scale,
            rpc_id: 1,
            pending_events: VecDeque::new(),
        }
    }

    /// Transmits `public/auth` (`client_credentials`) and arms `public/set_heartbeat`.
    ///
    /// # Errors
    ///
    /// Propagates wire send errors.
    pub fn authenticate_client_credentials(
        &mut self,
        client_id: &str,
        client_secret: &str,
    ) -> Result<()> {
        let id = self.next_id();
        let auth = format!(
            "{{\"jsonrpc\":\"2.0\",\"id\":{id},\"method\":\"public/auth\",\"params\":{{\"grant_type\":\"client_credentials\",\"client_id\":\"{client_id}\",\"client_secret\":\"{client_secret}\"}}}}"
        );
        self.transport.send_text(&auth)?;
        let hb_id = self.next_id();
        let hb = format!(
            "{{\"jsonrpc\":\"2.0\",\"id\":{hb_id},\"method\":\"public/set_heartbeat\",\"params\":{{\"interval\":15}}}}"
        );
        self.transport.send_text(&hb)
    }

    /// Arms exchange-side `private/enable_cancel_on_disconnect` for connection-drop safety.
    ///
    /// # Errors
    ///
    /// Propagates wire send errors.
    pub fn enable_cancel_on_disconnect(&mut self) -> Result<()> {
        let id = self.next_id();
        let rpc = format!(
            "{{\"jsonrpc\":\"2.0\",\"id\":{id},\"method\":\"private/enable_cancel_on_disconnect\",\"params\":{{\"scope\":\"connection\"}}}}"
        );
        self.transport.send_text(&rpc)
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

    fn next_id(&mut self) -> u64 {
        let id = self.rpc_id;
        self.rpc_id = self.rpc_id.saturating_add(1);
        id
    }

    /// Configures exchange-side Deribit `Mass-Quote Protection` (`private/set_mmp_config`) so rapid
    /// sweep executions automatically freeze quotes for `frozen_time_sec`.
    ///
    /// # Errors
    ///
    /// Propagates wire transport errors.
    pub fn configure_mmp(
        &mut self,
        currency: &str,
        interval_sec: u64,
        frozen_time_sec: u64,
        quantity_limit: f64,
        delta_limit: f64,
    ) -> Result<()> {
        let id = self.next_id();
        let rpc = format!(
            "{{\"jsonrpc\":\"2.0\",\"id\":{id},\"method\":\"private/set_mmp_config\",\"params\":{{\"index_name\":\"{currency}_usd\",\"interval\":{interval_sec},\"frozen_time\":{frozen_time_sec},\"quantity_limit\":{quantity_limit:.4},\"delta_limit\":{delta_limit:.4}}}}}"
        );
        self.transport.send_text(&rpc)
    }

    /// Submits an atomic `private/mass_quote` JSON-RPC 2.0 payload across an option surface.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `quotes` is empty or wire send fails.
    pub fn submit_mass_quote(
        &mut self,
        mmp_group: &str,
        quotes: &[DeribitMassQuoteItem],
    ) -> Result<()> {
        if quotes.is_empty() {
            return Err(Error::invalid(
                "deribit.mass_quote",
                "quotes slice cannot be empty",
            ));
        }
        let id = self.next_id();
        let mut items = Vec::with_capacity(quotes.len());
        for q in quotes {
            let side_s = match q.side {
                Side::Buy => "buy",
                Side::Sell => "sell",
            };
            let px = self.tick_scale.ticks_to_price_f64(q.price);
            items.push(format!(
                "{{\"instrument_name\":\"{}\",\"side\":\"{side_s}\",\"price\":{px:.4},\"amount\":{}}}",
                q.symbol,
                q.qty.0
            ));
        }
        let rpc = format!(
            "{{\"jsonrpc\":\"2.0\",\"id\":{id},\"method\":\"private/mass_quote\",\"params\":{{\"mmp_group\":\"{mmp_group}\",\"quotes\":[{}]}}}}",
            items.join(",")
        );
        self.transport.send_text(&rpc)
    }
}

impl<T: WireTransport> MarketDataFeed for DeribitAdapter<T> {
    fn health(&self) -> ConnectionHealth {
        if self.transport.is_connected() {
            ConnectionHealth::Healthy
        } else {
            ConnectionHealth::Disconnected
        }
    }

    fn subscribe_book(&mut self, symbol: SymbolId) -> Result<()> {
        let id = self.next_id();
        let rpc = format!(
            "{{\"jsonrpc\":\"2.0\",\"id\":{id},\"method\":\"public/subscribe\",\"params\":{{\"channels\":[\"book.{symbol}.100ms\"]}}}}"
        );
        self.transport.send_text(&rpc)
    }

    fn poll_next_event(&mut self) -> Result<Option<BookEvent>> {
        if let Some(ev) = self.pending_events.pop_front() {
            return Ok(Some(ev));
        }
        let Some(raw) = self.transport.recv_text()? else {
            return Ok(None);
        };
        if raw.contains("\"type\":\"test_request\"") {
            let id = self.next_id();
            let reply = format!(
                "{{\"jsonrpc\":\"2.0\",\"id\":{id},\"method\":\"public/test\",\"params\":{{}}}}"
            );
            self.transport.send_text(&reply)?;
            return Ok(None);
        }
        let notif: DeribitBookNotification =
            serde_json::from_str(&raw).map_err(|e| Error::ProtocolDecode {
                protocol: "DERIBIT_WS",
                reason: e.to_string(),
            })?;
        if notif.method != "subscription" {
            return Ok(None);
        }
        let sym = SymbolId::new(&notif.params.data.instrument_name)?;
        let ts = UnixNanos(notif.params.data.timestamp.saturating_mul(1_000_000));
        let timestamps = EventTimestamps {
            ts_event: ts,
            ts_wire: ts,
            ts_local: ts,
        };
        for entry in &notif.params.data.bids {
            let px_f = entry[1].as_f64().unwrap_or(0.0);
            let qty_f = entry[2].as_f64().unwrap_or(0.0);
            self.pending_events.push_back(BookEvent::UpdateLevel {
                symbol: sym,
                side: Side::Buy,
                price: self.tick_scale.price_f64_to_ticks_nearest(px_f)?,
                total_qty: LotQty(libm::round(qty_f) as i64),
                order_count: u32::from(qty_f > 0.0),
                timestamps,
            });
        }
        for entry in &notif.params.data.asks {
            let px_f = entry[1].as_f64().unwrap_or(0.0);
            let qty_f = entry[2].as_f64().unwrap_or(0.0);
            self.pending_events.push_back(BookEvent::UpdateLevel {
                symbol: sym,
                side: Side::Sell,
                price: self.tick_scale.price_f64_to_ticks_nearest(px_f)?,
                total_qty: LotQty(libm::round(qty_f) as i64),
                order_count: u32::from(qty_f > 0.0),
                timestamps,
            });
        }
        Ok(self.pending_events.pop_front())
    }
}

impl<T: WireTransport> ExecutionGateway for DeribitAdapter<T> {
    fn capabilities(&self) -> VenueCapabilities {
        VenueCapabilities {
            venue_id: VenueId(202),
            supports_amend: true,
            supports_multi_leg_options: true,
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
        let id = self.next_id();
        let method = match order.side {
            Side::Buy => "private/buy",
            Side::Sell => "private/sell",
        };
        let post_only = if order.flags.post_only {
            "true"
        } else {
            "false"
        };
        let rpc = match order.order_type {
            OrderType::Market | OrderType::MidpointPeg { limit_cap: None } => format!(
                "{{\"jsonrpc\":\"2.0\",\"id\":{id},\"method\":\"{method}\",\"params\":{{\"instrument_name\":\"{}\",\"amount\":{},\"type\":\"market\",\"label\":\"{}\"}}}}",
                order.symbol, order.original_qty.0, order.client_order_id.0
            ),
            OrderType::Limit { limit_price }
            | OrderType::MidpointPeg {
                limit_cap: Some(limit_price),
            } => {
                let px = self.tick_scale.ticks_to_price_f64(limit_price);
                format!(
                    "{{\"jsonrpc\":\"2.0\",\"id\":{id},\"method\":\"{method}\",\"params\":{{\"instrument_name\":\"{}\",\"amount\":{},\"type\":\"limit\",\"price\":{px:.4},\"post_only\":{post_only},\"label\":\"{}\"}}}}",
                    order.symbol, order.original_qty.0, order.client_order_id.0
                )
            }
        };
        self.transport.send_text(&rpc)?;
        Ok(None)
    }

    fn cancel_order(&mut self, client_order_id: ClientOrderId) -> Result<()> {
        let id = self.next_id();
        let rpc = format!(
            "{{\"jsonrpc\":\"2.0\",\"id\":{id},\"method\":\"private/cancel_by_label\",\"params\":{{\"label\":\"{}\"}}}}",
            client_order_id.0
        );
        self.transport.send_text(&rpc)
    }

    fn poll_execution_report(&mut self) -> Result<Option<LiveExecutionReport>> {
        let Some(raw) = self.transport.recv_text()? else {
            return Ok(None);
        };
        let upd: DeribitOrderUpdate =
            serde_json::from_str(&raw).map_err(|e| Error::ProtocolDecode {
                protocol: "DERIBIT_ORDER",
                reason: e.to_string(),
            })?;
        let cid = ClientOrderId(upd.label.parse().unwrap_or(0));
        let vid = VenueOrderId(upd.order_id);
        let ts = UnixNanos(upd.last_update_timestamp.saturating_mul(1_000_000));
        match upd.order_state.as_str() {
            "open" => Ok(Some(LiveExecutionReport::Accepted {
                client_order_id: cid,
                venue_order_id: vid,
                timestamp_ns: ts,
            })),
            "filled" => {
                let sym = SymbolId::new(&upd.instrument_name)?;
                let side = if upd.direction == "sell" {
                    Side::Sell
                } else {
                    Side::Buy
                };
                Ok(Some(LiveExecutionReport::Filled {
                    client_order_id: cid,
                    venue_order_id: vid,
                    symbol: sym,
                    side,
                    fill_price: self
                        .tick_scale
                        .price_f64_to_ticks_nearest(upd.average_price)?,
                    fill_qty: LotQty(upd.filled_amount),
                    role: LiquidityRole::Maker,
                    timestamp_ns: ts,
                }))
            }
            "cancelled" => Ok(Some(LiveExecutionReport::Canceled {
                client_order_id: cid,
                timestamp_ns: ts,
            })),
            _ => Ok(None),
        }
    }

    fn cancel_all_on_disconnect(&mut self) -> Result<usize> {
        let id = self.next_id();
        let rpc = format!(
            "{{\"jsonrpc\":\"2.0\",\"id\":{id},\"method\":\"private/cancel_all\",\"params\":{{}}}}"
        );
        self.transport.send_text(&rpc)?;
        Ok(1)
    }
}
