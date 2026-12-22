//! Native async TLS WebSocket (`TokioWsTransport` via `tokio-tungstenite` + `rustls`) and HTTPS
//! REST (`ReqwestRestClient` via `reqwest` + `rustls`) implementations (`feature = "net"`, `U6`).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crossbeam_queue::ArrayQueue;
use futures_util::{SinkExt as _, StreamExt as _};
use serde::Deserialize;
use stratyx_core::{Error, LotQty, PriceTicks, Result, TickScale};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

use crate::transport::WireTransport;

#[derive(Debug)]
enum WsOutboundCmd {
    Text(String),
    Binary(Vec<u8>),
    Shutdown,
}

/// Configuration for [`TokioWsTransport`] exponential-backoff auto-reconnect & bounded ring queues.
#[derive(Debug, Clone)]
pub struct TokioWsConfig {
    /// Target `ws://` or `wss://` endpoint URI.
    pub url: String,
    /// Initial reconnect backoff in milliseconds (`>= 10`).
    pub initial_backoff_ms: u64,
    /// Maximum reconnect backoff cap in milliseconds.
    pub max_backoff_ms: u64,
    /// Lock-free inbound queue capacity (`frames`).
    pub inbound_queue_capacity: usize,
}

impl TokioWsConfig {
    /// Creates a [`TokioWsConfig`] with institutional defaults (`100ms..5_000ms` backoff, `4096` ring).
    #[must_use]
    pub fn new(url: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            initial_backoff_ms: 100,
            max_backoff_ms: 5_000,
            inbound_queue_capacity: 4_096,
        }
    }
}

/// Production async `tokio-tungstenite` (`rustls` TLS) WebSocket client bridging lock-free
/// non-blocking [`WireTransport`] queues to a background Tokio task with Ping/Pong watchdog and
/// exponential-backoff auto-reconnect (`U6`).
#[derive(Debug)]
pub struct TokioWsTransport {
    connected: Arc<AtomicBool>,
    outbound_tx: mpsc::UnboundedSender<WsOutboundCmd>,
    inbound_text: Arc<ArrayQueue<String>>,
    inbound_bytes: Arc<ArrayQueue<Vec<u8>>>,
}

impl TokioWsTransport {
    /// Spawns the async WebSocket supervisor task on the active Tokio runtime handle.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `url` is empty or `inbound_queue_capacity == 0`.
    pub fn spawn_on(handle: &tokio::runtime::Handle, cfg: TokioWsConfig) -> Result<Self> {
        if cfg.url.trim().is_empty() || cfg.inbound_queue_capacity == 0 {
            return Err(Error::invalid(
                "tokio_ws.config",
                "url must be non-empty and inbound_queue_capacity >= 1",
            ));
        }
        let connected = Arc::new(AtomicBool::new(false));
        let inbound_text = Arc::new(ArrayQueue::new(cfg.inbound_queue_capacity));
        let inbound_bytes = Arc::new(ArrayQueue::new(cfg.inbound_queue_capacity));
        let (outbound_tx, mut outbound_rx) = mpsc::unbounded_channel::<WsOutboundCmd>();

        let conn_flag = Arc::clone(&connected);
        let q_text = Arc::clone(&inbound_text);
        let q_bytes = Arc::clone(&inbound_bytes);

        let _task = handle.spawn(async move {
            let mut backoff_ms = cfg.initial_backoff_ms.max(10);
            loop {
                match tokio_tungstenite::connect_async(&cfg.url).await {
                    Ok((ws_stream, _resp)) => {
                        conn_flag.store(true, Ordering::Release);
                        backoff_ms = cfg.initial_backoff_ms.max(10);
                        let (mut write_half, mut read_half) = ws_stream.split();

                        loop {
                            tokio::select! {
                                maybe_cmd = outbound_rx.recv() => {
                                    match maybe_cmd {
                                        Some(WsOutboundCmd::Text(t)) => {
                                            if write_half.send(Message::Text(t.into())).await.is_err() {
                                                break;
                                            }
                                        }
                                        Some(WsOutboundCmd::Binary(b)) => {
                                            if write_half.send(Message::Binary(b.into())).await.is_err() {
                                                break;
                                            }
                                        }
                                        Some(WsOutboundCmd::Shutdown) | None => {
                                            let _ = write_half.close().await;
                                            conn_flag.store(false, Ordering::Release);
                                            return;
                                        }
                                    }
                                }
                                maybe_msg = read_half.next() => {
                                    match maybe_msg {
                                        Some(Ok(Message::Text(txt))) => {
                                            let _ = q_text.push(txt.to_string());
                                        }
                                        Some(Ok(Message::Binary(bin))) => {
                                            let _ = q_bytes.push(bin.to_vec());
                                        }
                                        Some(Ok(Message::Ping(payload))) => {
                                            if write_half.send(Message::Pong(payload)).await.is_err() {
                                                break;
                                            }
                                        }
                                        Some(Ok(Message::Pong(_) | Message::Frame(_))) => {}
                                        Some(Ok(Message::Close(_))) | Some(Err(_)) | None => {
                                            break;
                                        }
                                    }
                                }
                            }
                        }
                        conn_flag.store(false, Ordering::Release);
                    }
                    Err(_) => {
                        conn_flag.store(false, Ordering::Release);
                    }
                }

                tokio::select! {
                    () = tokio::time::sleep(Duration::from_millis(backoff_ms)) => {
                        backoff_ms = (backoff_ms.saturating_mul(2)).min(cfg.max_backoff_ms.max(backoff_ms));
                    }
                    maybe_cmd = outbound_rx.recv() => {
                        if matches!(maybe_cmd, Some(WsOutboundCmd::Shutdown) | None) {
                            return;
                        }
                    }
                }
            }
        });

        Ok(Self {
            connected,
            outbound_tx,
            inbound_text,
            inbound_bytes,
        })
    }

    /// Signals graceful background WebSocket shutdown.
    pub fn shutdown(&self) {
        let _ = self.outbound_tx.send(WsOutboundCmd::Shutdown);
    }
}

impl Drop for TokioWsTransport {
    fn drop(&mut self) {
        let _ = self.outbound_tx.send(WsOutboundCmd::Shutdown);
    }
}

impl WireTransport for TokioWsTransport {
    fn is_connected(&self) -> bool {
        self.connected.load(Ordering::Acquire)
    }

    fn send_text(&mut self, payload: &str) -> Result<()> {
        self.outbound_tx
            .send(WsOutboundCmd::Text(payload.to_owned()))
            .map_err(|_| Error::invalid("tokio_ws.send_text", "WebSocket worker closed"))
    }

    fn recv_text(&mut self) -> Result<Option<String>> {
        Ok(self.inbound_text.pop())
    }

    fn send_bytes(&mut self, payload: &[u8]) -> Result<()> {
        self.outbound_tx
            .send(WsOutboundCmd::Binary(payload.to_vec()))
            .map_err(|_| Error::invalid("tokio_ws.send_bytes", "WebSocket worker closed"))
    }

    fn recv_bytes(&mut self) -> Result<Option<Vec<u8>>> {
        Ok(self.inbound_bytes.pop())
    }
}

/// Native async `reqwest` (`rustls` TLS) HTTPS REST & JSON-RPC client for venue depth snapshots,
/// historical pagination, and EVM RPC calls (`U6`).
#[derive(Debug, Clone)]
pub struct ReqwestRestClient {
    client: reqwest::Client,
}

impl ReqwestRestClient {
    /// Builds a TLS-enabled [`ReqwestRestClient`] with `timeout_ms`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::ProtocolDecode`] if TLS client initialization fails.
    pub fn new(timeout_ms: u64) -> Result<Self> {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_millis(timeout_ms.max(100)))
            .build()
            .map_err(|e| Error::ProtocolDecode {
                protocol: "REQWEST_TLS",
                reason: e.to_string(),
            })?;
        Ok(Self { client })
    }

    /// Executes an authenticated HTTPS `GET` returning the UTF-8 response body.
    ///
    /// # Errors
    ///
    /// Returns [`Error::ProtocolDecode`] on network or non-2xx HTTP status failure.
    pub async fn get_text(&self, url: &str, headers: &[(&str, &str)]) -> Result<String> {
        let mut req = self.client.get(url);
        for &(k, v) in headers {
            req = req.header(k, v);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| Error::ProtocolDecode {
                protocol: "HTTP_GET",
                reason: e.to_string(),
            })?
            .error_for_status()
            .map_err(|e| Error::ProtocolDecode {
                protocol: "HTTP_STATUS",
                reason: e.to_string(),
            })?;
        resp.text().await.map_err(|e| Error::ProtocolDecode {
            protocol: "HTTP_BODY",
            reason: e.to_string(),
        })
    }

    /// Executes an authenticated HTTPS `POST` with JSON body (`e.g. Alloy EVM eth_call / eth_sendRawTransaction`
    /// or `Alpaca / Binance REST` orders).
    ///
    /// # Errors
    ///
    /// Returns [`Error::ProtocolDecode`] on network or non-2xx HTTP status failure.
    pub async fn post_json(
        &self,
        url: &str,
        json_body: &str,
        headers: &[(&str, &str)],
    ) -> Result<String> {
        let mut req = self
            .client
            .post(url)
            .header("Content-Type", "application/json")
            .body(json_body.to_owned());
        for &(k, v) in headers {
            req = req.header(k, v);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| Error::ProtocolDecode {
                protocol: "HTTP_POST",
                reason: e.to_string(),
            })?
            .error_for_status()
            .map_err(|e| Error::ProtocolDecode {
                protocol: "HTTP_STATUS",
                reason: e.to_string(),
            })?;
        resp.text().await.map_err(|e| Error::ProtocolDecode {
            protocol: "HTTP_BODY",
            reason: e.to_string(),
        })
    }
}

/// Parsed Binance `/api/v3/depth` or `/fapi/v1/depth` REST L2 snapshot ready to feed directly into
/// [`stratyx_live::SnapshotDeltaSynchronizer::apply_snapshot`] (`U6`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedBinanceDepthSnapshot {
    /// Snapshot `lastUpdateId`.
    pub last_update_id: u64,
    /// Normalized `(PriceTicks, LotQty)` bid levels.
    pub bids: Vec<(PriceTicks, LotQty)>,
    /// Normalized `(PriceTicks, LotQty)` ask levels.
    pub asks: Vec<(PriceTicks, LotQty)>,
}

#[derive(Debug, Deserialize)]
struct RawBinanceRestSnapshot {
    #[serde(rename = "lastUpdateId")]
    last_update_id: u64,
    bids: Vec<[String; 2]>,
    asks: Vec<[String; 2]>,
}

/// Parses a Binance REST `/depth` JSON payload into fixed-point `(PriceTicks, LotQty)` ladders for
/// deterministic [`stratyx_live::SnapshotDeltaSynchronizer`] recovery.
///
/// # Errors
///
/// Returns [`Error::ProtocolDecode`] or [`Error::Validation`] if JSON is malformed.
pub fn parse_binance_rest_depth_snapshot(
    json_body: &str,
    tick_scale: TickScale,
    qty_scale: f64,
) -> Result<ParsedBinanceDepthSnapshot> {
    let raw: RawBinanceRestSnapshot =
        serde_json::from_str(json_body).map_err(|e| Error::ProtocolDecode {
            protocol: "BINANCE_REST_DEPTH",
            reason: e.to_string(),
        })?;
    let qs = qty_scale.max(1.0);
    let mut bids = Vec::with_capacity(raw.bids.len());
    for pair in &raw.bids {
        let px: f64 = pair[0].parse().unwrap_or(0.0);
        let q: f64 = pair[1].parse().unwrap_or(0.0);
        bids.push((
            tick_scale.price_f64_to_ticks_nearest(px)?,
            LotQty(libm::round(q * qs) as i64),
        ));
    }
    let mut asks = Vec::with_capacity(raw.asks.len());
    for pair in &raw.asks {
        let px: f64 = pair[0].parse().unwrap_or(0.0);
        let q: f64 = pair[1].parse().unwrap_or(0.0);
        asks.push((
            tick_scale.price_f64_to_ticks_nearest(px)?,
            LotQty(libm::round(q * qs) as i64),
        ));
    }
    Ok(ParsedBinanceDepthSnapshot {
        last_update_id: raw.last_update_id,
        bids,
        asks,
    })
}
