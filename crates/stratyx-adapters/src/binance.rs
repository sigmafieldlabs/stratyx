//! Binance (Spot & `USD-M / COIN-M` Perpetuals WebSocket `depthUpdate` + `order.place`) public
//! BYOK adapter (`AD04`).

use std::collections::VecDeque;

use serde::Deserialize;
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
use crate::signing::HmacSha256Signer;
use crate::transport::WireTransport;

#[derive(Debug, Deserialize)]
struct BinanceDepthUpdate {
    #[serde(default)]
    e: String,
    #[serde(rename = "E", default)]
    event_ms: u64,
    #[serde(default)]
    s: String,
    #[serde(rename = "U", default)]
    first_update_id: u64,
    #[serde(rename = "u", default)]
    final_update_id: u64,
    #[serde(default)]
    b: Vec<[String; 2]>,
    #[serde(default)]
    a: Vec<[String; 2]>,
}

#[derive(Debug, Deserialize)]
struct BinanceAggTrade {
    #[serde(default)]
    e: String,
    #[serde(rename = "E", default)]
    event_ms: u64,
    #[serde(default)]
    s: String,
    #[serde(rename = "p", default)]
    trade_px: String,
    #[serde(rename = "q", default)]
    trade_qty: String,
    #[serde(rename = "m", default)]
    buyer_is_maker: bool,
}

#[derive(Debug, Deserialize)]
struct BinanceExecReport {
    e: String,
    s: String,
    #[serde(rename = "c")]
    client_order_id: String,
    #[serde(rename = "i")]
    venue_order_id: u64,
    #[serde(rename = "S")]
    side: String,
    #[serde(rename = "x")]
    exec_type: String,
    #[serde(rename = "l", default)]
    last_qty: String,
    #[serde(rename = "L", default)]
    last_px: String,
    #[serde(rename = "m", default)]
    is_maker: bool,
    #[serde(rename = "E", default)]
    event_ms: u64,
}

/// Public BYOK Binance Spot & Perpetuals WebSocket connector (`AD04`).
#[derive(Debug)]
pub struct BinanceAdapter<T: WireTransport> {
    config: AdapterEndpointConfig,
    transport: T,
    tick_scale: TickScale,
    qty_scale: f64,
    pending_events: VecDeque<BookEvent>,
    last_sequence_range: Option<(u64, u64)>,
    api_key: Option<String>,
    signer: Option<HmacSha256Signer>,
    signing_clock_ms: u64,
}

impl<T: WireTransport> BinanceAdapter<T> {
    /// Creates a [`BinanceAdapter`] scaling fractional crypto sizes by `qty_scale` (e.g. `1_000.0` for milli-BTC lots).
    #[must_use]
    pub fn new(
        config: AdapterEndpointConfig,
        transport: T,
        tick_scale: TickScale,
        qty_scale: f64,
    ) -> Self {
        Self {
            config,
            transport,
            tick_scale,
            qty_scale: qty_scale.max(1.0),
            pending_events: VecDeque::new(),
            last_sequence_range: None,
            api_key: None,
            signer: None,
            signing_clock_ms: 1_797_800_000_000,
        }
    }

    /// Attaches caller-supplied BYOK `api_key` and HMAC-SHA256 `api_secret` so `order.place` and
    /// `order.cancel` automatically include cryptographic `apiKey`, `timestamp`, and `signature` fields.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `api_key` or `api_secret` is empty.
    pub fn with_hmac_credentials(
        mut self,
        api_key: &str,
        api_secret: &str,
        clock_ms: u64,
    ) -> Result<Self> {
        if api_key.trim().is_empty() {
            return Err(Error::invalid(
                "binance.api_key",
                "API key cannot be empty",
            ));
        }
        self.api_key = Some(api_key.to_owned());
        self.signer = Some(HmacSha256Signer::new(api_secret.as_bytes())?);
        self.signing_clock_ms = clock_ms;
        Ok(self)
    }

    /// Updates the millisecond timestamp used for signed WebSocket API order payloads.
    pub fn set_signing_clock_ms(&mut self, clock_ms: u64) {
        self.signing_clock_ms = clock_ms;
    }

    /// Bound endpoint configuration.
    #[must_use]
    pub const fn endpoint_config(&self) -> &AdapterEndpointConfig {
        &self.config
    }

    /// Last observed `(U, u)` update-ID range from `@depthUpdate` for [`stratyx_live::SnapshotDeltaSynchronizer`].
    #[must_use]
    pub const fn last_sequence_range(&self) -> Option<(u64, u64)> {
        self.last_sequence_range
    }

    /// Mutable access to wire transport.
    pub fn transport_mut(&mut self) -> &mut T {
        &mut self.transport
    }
}

impl<T: WireTransport> MarketDataFeed for BinanceAdapter<T> {
    fn health(&self) -> ConnectionHealth {
        if self.transport.is_connected() {
            ConnectionHealth::Healthy
        } else {
            ConnectionHealth::Disconnected
        }
    }

    fn subscribe_book(&mut self, symbol: SymbolId) -> Result<()> {
        let lower = symbol.to_string().to_ascii_lowercase();
        let frame = format!(
            "{{\"method\":\"SUBSCRIBE\",\"params\":[\"{lower}@depth@100ms\",\"{lower}@aggTrade\"],\"id\":1}}"
        );
        self.transport.send_text(&frame)
    }

    fn poll_next_event(&mut self) -> Result<Option<BookEvent>> {
        if let Some(ev) = self.pending_events.pop_front() {
            return Ok(Some(ev));
        }
        let Some(raw) = self.transport.recv_text()? else {
            return Ok(None);
        };
        // Ignore subscription ACK / ping-pong control envelopes without erroring
        if raw.contains("\"result\":null") {
            return Ok(None);
        }
        if raw.contains("\"aggTrade\"") {
            let tr: BinanceAggTrade =
                serde_json::from_str(&raw).map_err(|e| Error::ProtocolDecode {
                    protocol: "BINANCE_AGG_TRADE",
                    reason: e.to_string(),
                })?;
            if tr.e == "aggTrade" {
                let sym = SymbolId::new(&tr.s)?;
                let ts = UnixNanos(tr.event_ms.saturating_mul(1_000_000));
                let px_f: f64 = tr.trade_px.parse().unwrap_or(0.0);
                let q_f: f64 = tr.trade_qty.parse().unwrap_or(0.0);
                return Ok(Some(BookEvent::ExecuteOrder {
                    symbol: sym,
                    maker_order_id: VenueOrderId(0),
                    aggressor_side: if tr.buyer_is_maker {
                        Side::Sell
                    } else {
                        Side::Buy
                    },
                    price: self.tick_scale.price_f64_to_ticks_nearest(px_f)?,
                    qty: LotQty(libm::round(q_f * self.qty_scale) as i64),
                    timestamps: EventTimestamps {
                        ts_event: ts,
                        ts_wire: ts,
                        ts_local: ts,
                    },
                }));
            }
        }
        let depth: BinanceDepthUpdate =
            serde_json::from_str(&raw).map_err(|e| Error::ProtocolDecode {
                protocol: "BINANCE_WS",
                reason: e.to_string(),
            })?;
        if depth.e != "depthUpdate" {
            return Ok(None);
        }
        self.last_sequence_range = Some((depth.first_update_id, depth.final_update_id));
        let sym = SymbolId::new(&depth.s)?;
        let ts = UnixNanos(depth.event_ms.saturating_mul(1_000_000));
        let timestamps = EventTimestamps {
            ts_event: ts,
            ts_wire: ts,
            ts_local: ts,
        };
        for pair in &depth.b {
            let px_f: f64 = pair[0].parse().unwrap_or(0.0);
            let q_f: f64 = pair[1].parse().unwrap_or(0.0);
            let px = self.tick_scale.price_f64_to_ticks_nearest(px_f)?;
            let qty = LotQty(libm::round(q_f * self.qty_scale) as i64);
            self.pending_events.push_back(BookEvent::UpdateLevel {
                symbol: sym,
                side: Side::Buy,
                price: px,
                total_qty: qty,
                order_count: u32::from(qty.0 > 0),
                timestamps,
            });
        }
        for pair in &depth.a {
            let px_f: f64 = pair[0].parse().unwrap_or(0.0);
            let q_f: f64 = pair[1].parse().unwrap_or(0.0);
            let px = self.tick_scale.price_f64_to_ticks_nearest(px_f)?;
            let qty = LotQty(libm::round(q_f * self.qty_scale) as i64);
            self.pending_events.push_back(BookEvent::UpdateLevel {
                symbol: sym,
                side: Side::Sell,
                price: px,
                total_qty: qty,
                order_count: u32::from(qty.0 > 0),
                timestamps,
            });
        }
        Ok(self.pending_events.pop_front())
    }
}

impl<T: WireTransport> ExecutionGateway for BinanceAdapter<T> {
    fn capabilities(&self) -> VenueCapabilities {
        VenueCapabilities {
            venue_id: VenueId(201),
            supports_amend: true,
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
        let side_s = match order.side {
            Side::Buy => "BUY",
            Side::Sell => "SELL",
        };
        let tif_s = if order.flags.post_only {
            "GTX"
        } else {
            match order.tif {
                TimeInForce::Ioc => "IOC",
                TimeInForce::Fok => "FOK",
                TimeInForce::Day | TimeInForce::Gtc | TimeInForce::Gtd { .. } => "GTC",
            }
        };
        let qty_float = (order.original_qty.0 as f64) / self.qty_scale;
        let auth_suffix = if let (Some(key), Some(signer)) = (&self.api_key, &self.signer) {
            let ts = self.signing_clock_ms;
            let qs = format!(
                "apiKey={key}&newClientOrderId={}&quantity={qty_float:.6}&side={side_s}&symbol={}&timestamp={ts}",
                order.client_order_id.0, order.symbol
            );
            let sig = signer.sign_hex(qs.as_bytes())?;
            format!(",\"apiKey\":\"{key}\",\"timestamp\":{ts},\"signature\":\"{sig}\"")
        } else {
            String::new()
        };
        let frame = match order.order_type {
            OrderType::Market | OrderType::MidpointPeg { limit_cap: None } => format!(
                "{{\"id\":\"{}\",\"method\":\"order.place\",\"params\":{{\"symbol\":\"{}\",\"side\":\"{side_s}\",\"type\":\"MARKET\",\"quantity\":\"{qty_float:.6}\",\"newClientOrderId\":\"{}\"{auth_suffix}}}}}",
                order.client_order_id.0, order.symbol, order.client_order_id.0
            ),
            OrderType::Limit { limit_price }
            | OrderType::MidpointPeg {
                limit_cap: Some(limit_price),
            } => {
                let px_s = format!(
                    "{:.prec$}",
                    self.tick_scale.ticks_to_price_f64(limit_price),
                    prec = self.tick_scale.decimals() as usize
                );
                format!(
                    "{{\"id\":\"{}\",\"method\":\"order.place\",\"params\":{{\"symbol\":\"{}\",\"side\":\"{side_s}\",\"type\":\"LIMIT\",\"timeInForce\":\"{tif_s}\",\"price\":\"{px_s}\",\"quantity\":\"{qty_float:.6}\",\"newClientOrderId\":\"{}\"{auth_suffix}}}}}",
                    order.client_order_id.0, order.symbol, order.client_order_id.0
                )
            }
        };
        self.transport.send_text(&frame)?;
        Ok(None)
    }

    fn cancel_order(&mut self, client_order_id: ClientOrderId) -> Result<()> {
        let auth_suffix = if let (Some(key), Some(signer)) = (&self.api_key, &self.signer) {
            let ts = self.signing_clock_ms;
            let qs = format!(
                "apiKey={key}&origClientOrderId={}&timestamp={ts}",
                client_order_id.0
            );
            let sig = signer.sign_hex(qs.as_bytes())?;
            format!(",\"apiKey\":\"{key}\",\"timestamp\":{ts},\"signature\":\"{sig}\"")
        } else {
            String::new()
        };
        let frame = format!(
            "{{\"id\":\"c{}\",\"method\":\"order.cancel\",\"params\":{{\"origClientOrderId\":\"{}\"{auth_suffix}}}}}",
            client_order_id.0, client_order_id.0
        );
        self.transport.send_text(&frame)
    }

    fn poll_execution_report(&mut self) -> Result<Option<LiveExecutionReport>> {
        let Some(raw) = self.transport.recv_text()? else {
            return Ok(None);
        };
        let rep: BinanceExecReport =
            serde_json::from_str(&raw).map_err(|e| Error::ProtocolDecode {
                protocol: "BINANCE_EXEC",
                reason: e.to_string(),
            })?;
        if rep.e != "executionReport" {
            return Ok(None);
        }
        let cid = ClientOrderId(rep.client_order_id.parse().unwrap_or(0));
        let vid = VenueOrderId(rep.venue_order_id);
        let ts = UnixNanos(rep.event_ms.saturating_mul(1_000_000));
        match rep.exec_type.as_str() {
            "NEW" => Ok(Some(LiveExecutionReport::Accepted {
                client_order_id: cid,
                venue_order_id: vid,
                timestamp_ns: ts,
            })),
            "TRADE" => {
                let sym = SymbolId::new(&rep.s)?;
                let side = if rep.side == "SELL" {
                    Side::Sell
                } else {
                    Side::Buy
                };
                let px_f: f64 = rep.last_px.parse().unwrap_or(0.0);
                let q_f: f64 = rep.last_qty.parse().unwrap_or(0.0);
                Ok(Some(LiveExecutionReport::Filled {
                    client_order_id: cid,
                    venue_order_id: vid,
                    symbol: sym,
                    side,
                    fill_price: self.tick_scale.price_f64_to_ticks_nearest(px_f)?,
                    fill_qty: LotQty(libm::round(q_f * self.qty_scale) as i64),
                    role: if rep.is_maker {
                        LiquidityRole::Maker
                    } else {
                        LiquidityRole::Taker
                    },
                    timestamp_ns: ts,
                }))
            }
            "CANCELED" | "EXPIRED" => Ok(Some(LiveExecutionReport::Canceled {
                client_order_id: cid,
                timestamp_ns: ts,
            })),
            "REJECTED" => Ok(Some(LiveExecutionReport::Rejected {
                client_order_id: cid,
                reason: String::from("BINANCE_ORDER_REJECTED"),
                timestamp_ns: ts,
            })),
            _ => Ok(None),
        }
    }

    fn cancel_all_on_disconnect(&mut self) -> Result<usize> {
        let frame = "{\"id\":\"cod_all\",\"method\":\"openOrders.cancelAll\",\"params\":{}}";
        self.transport.send_text(frame)?;
        Ok(1)
    }
}
