//! Hyperliquid (On-Chain L1 CLOB Spot & Perpetuals WebSocket + Action Envelope) public BYOK
//! adapter (`AD06`).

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
use crate::signing::{Secp256k1Eip712Signer, keccak256};
use crate::transport::WireTransport;

#[derive(Debug, Deserialize)]
struct HlL2Level {
    px: String,
    sz: String,
    n: u32,
}

#[derive(Debug, Deserialize)]
struct HlL2Data {
    coin: String,
    time: u64,
    levels: [Vec<HlL2Level>; 2],
}

#[derive(Debug, Deserialize)]
struct HlL2Envelope {
    channel: String,
    data: HlL2Data,
}

#[derive(Debug, Deserialize)]
struct HlOrderFill {
    cloid: u64,
    oid: u64,
    coin: String,
    side: String,
    px: String,
    sz: String,
    time: u64,
}

/// Public BYOK Hyperliquid L1 CLOB connector (`AD06`).
#[derive(Debug)]
pub struct HyperliquidAdapter<T: WireTransport> {
    config: AdapterEndpointConfig,
    transport: T,
    tick_scale: TickScale,
    nonce_counter: u64,
    pending_events: VecDeque<BookEvent>,
}

impl<T: WireTransport> HyperliquidAdapter<T> {
    /// Creates a [`HyperliquidAdapter`].
    #[must_use]
    pub fn new(
        config: AdapterEndpointConfig,
        transport: T,
        tick_scale: TickScale,
        initial_nonce: u64,
    ) -> Self {
        Self {
            config,
            transport,
            tick_scale,
            nonce_counter: initial_nonce,
            pending_events: VecDeque::new(),
        }
    }

    /// Subscribes to authenticated Hyperliquid `orderUpdates` and `userFills` streams for `wallet_hex`.
    ///
    /// # Errors
    ///
    /// Propagates wire send errors.
    pub fn subscribe_user_events(&mut self, wallet_hex: &str) -> Result<()> {
        let frame = format!(
            "{{\"method\":\"subscribe\",\"subscription\":{{\"type\":\"userFills\",\"user\":\"{wallet_hex}\"}}}}"
        );
        self.transport.send_text(&frame)
    }

    /// Submits an EIP-712 / Secp256k1 cryptographically signed L1 order envelope.
    ///
    /// # Errors
    ///
    /// Propagates ECDSA signing or wire send errors.
    pub fn submit_signed_order(
        &mut self,
        order: &Order,
        signer: &Secp256k1Eip712Signer,
    ) -> Result<()> {
        let nonce = self.nonce_counter;
        self.nonce_counter = self.nonce_counter.saturating_add(1);
        let px_f = match order.order_type {
            OrderType::Limit { limit_price }
            | OrderType::MidpointPeg {
                limit_cap: Some(limit_price),
            } => self.tick_scale.ticks_to_price_f64(limit_price),
            OrderType::Market | OrderType::MidpointPeg { limit_cap: None } => 0.0,
        };
        let action = format!(
            "{{\"type\":\"order\",\"coin\":\"{}\",\"p\":\"{px_f:.4}\",\"s\":\"{}\",\"nonce\":{nonce}}}",
            order.symbol, order.original_qty.0
        );
        let digest = keccak256(action.as_bytes());
        let sig = signer.sign_digest_recoverable(&digest)?;
        let sig_json = sig.to_hyperliquid_json();
        let frame = format!(
            "{{\"action\":{action},\"nonce\":{nonce},\"signature\":{sig_json}}}"
        );
        self.transport.send_text(&frame)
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

    /// Arms Hyperliquid's L1 `scheduleCancel` dead-man's switch (`Cancel-On-Disconnect`) at `cancel_time_ms`.
    ///
    /// # Errors
    ///
    /// Propagates wire transport errors.
    pub fn arm_schedule_cancel(&mut self, cancel_time_ms: u64) -> Result<()> {
        let nonce = self.nonce_counter;
        self.nonce_counter = self.nonce_counter.saturating_add(1);
        let frame = format!(
            "{{\"action\":{{\"type\":\"scheduleCancel\",\"time\":{cancel_time_ms}}},\"nonce\":{nonce}}}"
        );
        self.transport.send_text(&frame)
    }
}

impl<T: WireTransport> MarketDataFeed for HyperliquidAdapter<T> {
    fn health(&self) -> ConnectionHealth {
        if self.transport.is_connected() {
            ConnectionHealth::Healthy
        } else {
            ConnectionHealth::Disconnected
        }
    }

    fn subscribe_book(&mut self, symbol: SymbolId) -> Result<()> {
        let frame = format!(
            "{{\"method\":\"subscribe\",\"subscription\":{{\"type\":\"l2Book\",\"coin\":\"{symbol}\"}}}}"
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
        let env: HlL2Envelope = serde_json::from_str(&raw).map_err(|e| Error::ProtocolDecode {
            protocol: "HYPERLIQUID_L2",
            reason: e.to_string(),
        })?;
        if env.channel != "l2Book" {
            return Ok(None);
        }
        let sym = SymbolId::new(&env.data.coin)?;
        let ts = UnixNanos(env.data.time.saturating_mul(1_000_000));
        let timestamps = EventTimestamps {
            ts_event: ts,
            ts_wire: ts,
            ts_local: ts,
        };
        for lvl in &env.data.levels[0] {
            let px_f: f64 = lvl.px.parse().unwrap_or(0.0);
            let sz_f: f64 = lvl.sz.parse().unwrap_or(0.0);
            self.pending_events.push_back(BookEvent::UpdateLevel {
                symbol: sym,
                side: Side::Buy,
                price: self.tick_scale.price_f64_to_ticks_nearest(px_f)?,
                total_qty: LotQty(libm::round(sz_f) as i64),
                order_count: lvl.n,
                timestamps,
            });
        }
        for lvl in &env.data.levels[1] {
            let px_f: f64 = lvl.px.parse().unwrap_or(0.0);
            let sz_f: f64 = lvl.sz.parse().unwrap_or(0.0);
            self.pending_events.push_back(BookEvent::UpdateLevel {
                symbol: sym,
                side: Side::Sell,
                price: self.tick_scale.price_f64_to_ticks_nearest(px_f)?,
                total_qty: LotQty(libm::round(sz_f) as i64),
                order_count: lvl.n,
                timestamps,
            });
        }
        Ok(self.pending_events.pop_front())
    }
}

impl<T: WireTransport> ExecutionGateway for HyperliquidAdapter<T> {
    fn capabilities(&self) -> VenueCapabilities {
        VenueCapabilities {
            venue_id: VenueId(203),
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
        let nonce = self.nonce_counter;
        self.nonce_counter = self.nonce_counter.saturating_add(1);
        let is_buy = if order.side == Side::Buy {
            "true"
        } else {
            "false"
        };
        let tif = if order.flags.post_only {
            "Alo"
        } else {
            match order.tif {
                TimeInForce::Ioc | TimeInForce::Fok => "Ioc",
                TimeInForce::Day | TimeInForce::Gtc | TimeInForce::Gtd { .. } => "Gtc",
            }
        };
        let px_f = match order.order_type {
            OrderType::Limit { limit_price }
            | OrderType::MidpointPeg {
                limit_cap: Some(limit_price),
            } => self.tick_scale.ticks_to_price_f64(limit_price),
            OrderType::Market | OrderType::MidpointPeg { limit_cap: None } => 0.0,
        };
        let frame = format!(
            "{{\"action\":{{\"type\":\"order\",\"orders\":[{{\"coin\":\"{}\",\"b\":{is_buy},\"p\":\"{px_f:.4}\",\"s\":\"{}\",\"r\":false,\"t\":{{\"limit\":{{\"tif\":\"{tif}\"}}}},\"c\":\"0x{:032x}\"}}],\"grouping\":\"na\"}},\"nonce\":{nonce}}}",
            order.symbol, order.original_qty.0, order.client_order_id.0
        );
        self.transport.send_text(&frame)?;
        Ok(None)
    }

    fn cancel_order(&mut self, client_order_id: ClientOrderId) -> Result<()> {
        let nonce = self.nonce_counter;
        self.nonce_counter = self.nonce_counter.saturating_add(1);
        let frame = format!(
            "{{\"action\":{{\"type\":\"cancelByCloid\",\"cancels\":[{{\"cloid\":\"0x{:032x}\"}}]}},\"nonce\":{nonce}}}",
            client_order_id.0
        );
        self.transport.send_text(&frame)
    }

    fn poll_execution_report(&mut self) -> Result<Option<LiveExecutionReport>> {
        let Some(raw) = self.transport.recv_text()? else {
            return Ok(None);
        };
        let fill: HlOrderFill = serde_json::from_str(&raw).map_err(|e| Error::ProtocolDecode {
            protocol: "HYPERLIQUID_FILL",
            reason: e.to_string(),
        })?;
        let sym = SymbolId::new(&fill.coin)?;
        let px_f: f64 = fill.px.parse().unwrap_or(0.0);
        let sz_f: f64 = fill.sz.parse().unwrap_or(0.0);
        Ok(Some(LiveExecutionReport::Filled {
            client_order_id: ClientOrderId(fill.cloid),
            venue_order_id: VenueOrderId(fill.oid),
            symbol: sym,
            side: if fill.side == "A" {
                Side::Sell
            } else {
                Side::Buy
            },
            fill_price: self.tick_scale.price_f64_to_ticks_nearest(px_f)?,
            fill_qty: LotQty(libm::round(sz_f) as i64),
            role: LiquidityRole::Maker,
            timestamp_ns: UnixNanos(fill.time.saturating_mul(1_000_000)),
        }))
    }
}
