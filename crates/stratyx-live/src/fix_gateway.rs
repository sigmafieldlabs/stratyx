//! Standard institutional `FIX 4.2 / 4.4` Session State Machine (`Logon 35=A`, `Logout 35=5`,
//! `Heartbeat 35=0`, `TestRequest 35=1`, `ResendRequest 35=2`, `SequenceReset-GapFill 35=4`) and
//! Order-Entry / Drop-Copy [`ExecutionGateway`] implementation.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use stratyx_core::{
    ClientOrderId, Error, LiquidityRole, LotQty, PriceTicks, Result, Side, SymbolId, TickScale,
    UnixNanos, VenueId, VenueOrderId,
};
use stratyx_oms::{Order, OrderType};
use stratyx_wire::{
    FixCancelRequest, FixNewOrderSingle, FixSessionHeader, FixTagCursor, encode_fix_cancel_request,
    encode_fix_heartbeat, encode_fix_new_order_single, parse_fix_decimal_scaled,
};

use crate::gateway::{ConnectionHealth, ExecutionGateway, LiveExecutionReport, VenueCapabilities};
use crate::transport::WireTransport;

/// Deployment environment target (`Paper / Sandbox / Testnet` vs. `Live Production`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum AdapterEnvironment {
    /// Simulated brokerage paper account or exchange sandbox/UAT session.
    PaperOrTestnet,
    /// Live capital production gateway endpoint.
    LiveProduction,
}

/// Explicit caller-supplied endpoint configuration for a live wire session or gateway.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct AdapterEndpointConfig {
    /// Canonical session or gateway identifier (for example `"fix-dma-01"`).
    pub venue_slug: String,
    /// Paper/UAT vs. Live production environment selector.
    pub environment: AdapterEnvironment,
    /// Primary FIX, TCP, or WebSocket endpoint URI.
    pub primary_endpoint: String,
    /// Optional secondary snapshot or recovery URI.
    pub rest_endpoint: Option<String>,
    /// Enable session `Cancel-On-Disconnect` (`COD`) when supported.
    pub cancel_on_disconnect: bool,
}

impl AdapterEndpointConfig {
    /// Convenience constructor for a paper/UAT endpoint configuration.
    #[must_use]
    pub fn paper(slug: &str, endpoint: &str) -> Self {
        Self {
            venue_slug: slug.to_owned(),
            environment: AdapterEnvironment::PaperOrTestnet,
            primary_endpoint: endpoint.to_owned(),
            rest_endpoint: None,
            cancel_on_disconnect: true,
        }
    }
}

/// Lifecycle state of an institutional `FIX 4.2 / 4.4` initiator session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum FixSessionState {
    /// Socket connected or initialized prior to `Logon (35=A)`.
    Disconnected,
    /// Outbound `Logon (35=A)` sent; awaiting counterparty `Logon` confirmation.
    LogonSent,
    /// Authenticated, sequence-synchronized active trading session.
    Active,
    /// Inbound `34=MsgSeqNum` gap detected; `ResendRequest (35=2)` transmitted and awaiting replay/gap-fill.
    RecoveryAwaitingResend,
    /// Graceful `Logout (35=5)` completed.
    LoggedOut,
}

/// Standard institutional `FIX 4.2 / 4.4` initiator, session recovery state machine, and
/// [`ExecutionGateway`].
#[derive(Debug)]
pub struct FixExecutionAdapter<T: WireTransport> {
    config: AdapterEndpointConfig,
    transport: T,
    begin_string: String,
    sender_comp_id: String,
    target_comp_id: String,
    tick_scale: TickScale,
    session_state: FixSessionState,
    outbound_seq: u64,
    expected_inbound_seq: u64,
    working_orders: BTreeMap<ClientOrderId, (SymbolId, Side)>,
}

impl<T: WireTransport> FixExecutionAdapter<T> {
    /// Constructs a [`FixExecutionAdapter`] (`begin_string` e.g. `"FIX.4.2"` or `"FIX.4.4"`).
    #[must_use]
    pub fn new(
        config: AdapterEndpointConfig,
        transport: T,
        begin_string: &str,
        sender_comp_id: &str,
        target_comp_id: &str,
        tick_scale: TickScale,
    ) -> Self {
        Self {
            config,
            transport,
            begin_string: begin_string.to_owned(),
            sender_comp_id: sender_comp_id.to_owned(),
            target_comp_id: target_comp_id.to_owned(),
            tick_scale,
            session_state: FixSessionState::Disconnected,
            outbound_seq: 1,
            expected_inbound_seq: 1,
            working_orders: BTreeMap::new(),
        }
    }

    /// Bound endpoint configuration.
    #[must_use]
    pub const fn endpoint_config(&self) -> &AdapterEndpointConfig {
        &self.config
    }

    /// Current FIX session state (`Disconnected`, `LogonSent`, `Active`, `RecoveryAwaitingResend`, `LoggedOut`).
    #[must_use]
    pub const fn session_state(&self) -> FixSessionState {
        self.session_state
    }

    /// Expected next inbound `34=MsgSeqNum`.
    #[must_use]
    pub const fn expected_inbound_seq(&self) -> u64 {
        self.expected_inbound_seq
    }

    /// Mutable access to wire transport.
    pub fn transport_mut(&mut self) -> &mut T {
        &mut self.transport
    }

    fn next_out_seq(&mut self) -> u64 {
        let s = self.outbound_seq;
        self.outbound_seq = self.outbound_seq.saturating_add(1);
        s
    }

    fn encode_admin_frame(&mut self, msg_type: &str, extra_tags: &str) -> Vec<u8> {
        let seq = self.next_out_seq();
        let body = format!(
            "35={msg_type}\x0149={}\x0156={}\x0134={seq}\x0152=20261221-12:00:00.000\x01{extra_tags}",
            self.sender_comp_id, self.target_comp_id
        );
        let prefix = format!("8={}\x019={}\x01{body}", self.begin_string, body.len());
        let csum: u32 = prefix.as_bytes().iter().map(|&b| u32::from(b)).sum::<u32>() % 256;
        let full = format!("{prefix}10={csum:03}\x01");
        full.into_bytes()
    }

    /// Transmits an institutional `Logon (35=A)` with `98=0 (EncryptMethod=None)`, `108=HeartBtInt`,
    /// and optional `141=Y (ResetSeqNumFlag)`.
    ///
    /// # Errors
    ///
    /// Propagates transport send errors.
    pub fn send_logon(&mut self, heartbeat_interval_sec: u32, reset_seq_num: bool) -> Result<()> {
        if reset_seq_num {
            self.outbound_seq = 1;
            self.expected_inbound_seq = 1;
        }
        let rst = if reset_seq_num { "141=Y\x01" } else { "" };
        let frame = self.encode_admin_frame(
            "A",
            &format!("98=0\x01108={heartbeat_interval_sec}\x01{rst}"),
        );
        self.transport.send_bytes(&frame)?;
        self.session_state = FixSessionState::LogonSent;
        Ok(())
    }

    /// Transmits a graceful `Logout (35=5)` frame.
    ///
    /// # Errors
    ///
    /// Propagates transport send errors.
    pub fn send_logout(&mut self, reason_text: Option<&str>) -> Result<()> {
        let extra = reason_text.map_or_else(String::new, |t| format!("58={t}\x01"));
        let frame = self.encode_admin_frame("5", &extra);
        self.transport.send_bytes(&frame)?;
        self.session_state = FixSessionState::LoggedOut;
        Ok(())
    }

    /// Transmits a `TestRequest (35=1)` probing liveness with `112=TestReqID`.
    ///
    /// # Errors
    ///
    /// Propagates transport send errors.
    pub fn send_test_request(&mut self, test_req_id: &str) -> Result<()> {
        let frame = self.encode_admin_frame("1", &format!("112={test_req_id}\x01"));
        self.transport.send_bytes(&frame)
    }

    /// Transmits a `ResendRequest (35=2)` requesting replay from `7=BeginSeqNo` through `16=EndSeqNo`
    /// (`0` = infinity / all subsequent messages).
    ///
    /// # Errors
    ///
    /// Propagates transport send errors.
    pub fn send_resend_request(&mut self, begin_seq_no: u64, end_seq_no: u64) -> Result<()> {
        let frame =
            self.encode_admin_frame("2", &format!("7={begin_seq_no}\x0116={end_seq_no}\x01"));
        self.transport.send_bytes(&frame)?;
        self.session_state = FixSessionState::RecoveryAwaitingResend;
        Ok(())
    }

    /// Transmits a `SequenceReset-GapFill (35=4, 123=Y)` advancing counterparty sequence expectation
    /// over administrative messages to `36=NewSeqNo`.
    ///
    /// # Errors
    ///
    /// Propagates transport send errors.
    pub fn send_sequence_reset_gap_fill(&mut self, new_seq_no: u64) -> Result<()> {
        let frame = self.encode_admin_frame("4", &format!("123=Y\x0136={new_seq_no}\x01"));
        self.transport.send_bytes(&frame)
    }

    /// Sends a stack-encoded `Heartbeat (35=0)` (optionally replying to `TestRequest 112=TestReqID`).
    ///
    /// # Errors
    ///
    /// Propagates FIX encoding or transport errors.
    pub fn send_heartbeat(&mut self, test_req_id: Option<&[u8]>) -> Result<()> {
        let seq = self.next_out_seq();
        let hdr = FixSessionHeader {
            begin_string: self.begin_string.as_bytes(),
            sender_comp_id: self.sender_comp_id.as_bytes(),
            target_comp_id: self.target_comp_id.as_bytes(),
            msg_seq_num: seq,
            sending_time_utc: b"20261221-12:00:00.000",
        };
        let mut buf = [0_u8; 256];
        let n = encode_fix_heartbeat(&hdr, test_req_id, &mut buf)?;
        self.transport.send_bytes(&buf[..n])
    }

    /// Transmits an institutional `OrderCancelReplaceRequest (35=G)` modifying price and/or quantity
    /// on a working order (`orig_cl_ord_id -> new_cl_ord_id`).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `orig_cl_ord_id` is not tracked in `working_orders`.
    pub fn amend_order(
        &mut self,
        orig_cl_ord_id: ClientOrderId,
        new_cl_ord_id: ClientOrderId,
        new_limit_price: PriceTicks,
        new_qty: LotQty,
    ) -> Result<()> {
        let Some(&(sym, side)) = self.working_orders.get(&orig_cl_ord_id) else {
            return Err(Error::invalid(
                "fix.amend_orig_cl_ord_id",
                "cannot encode FIX OrderCancelReplaceRequest (35=G) for unknown ClientOrderId",
            ));
        };
        let side_c = match side {
            Side::Buy => '1',
            Side::Sell => '2',
        };
        let px = self.tick_scale.ticks_to_price_f64(new_limit_price);
        let extra = format!(
            "11={}\x0141={}\x0155={sym}\x0154={side_c}\x0138={}\x0140=2\x0144={px:.prec$}\x01",
            new_cl_ord_id.0,
            orig_cl_ord_id.0,
            new_qty.0,
            prec = self.tick_scale.decimals() as usize
        );
        let frame = self.encode_admin_frame("G", &extra);
        self.transport.send_bytes(&frame)?;
        self.working_orders.remove(&orig_cl_ord_id);
        self.working_orders.insert(new_cl_ord_id, (sym, side));
        Ok(())
    }

    /// Transmits a `RequestForPositions (35=AN)` frame for startup position reconciliation.
    ///
    /// # Errors
    ///
    /// Propagates transport send errors.
    pub fn request_startup_positions(&mut self, account_code: &str, req_id: &str) -> Result<()> {
        let extra = format!("710={req_id}\x01724=0\x011={account_code}\x01");
        let frame = self.encode_admin_frame("AN", &extra);
        self.transport.send_bytes(&frame)
    }
}

impl<T: WireTransport> ExecutionGateway for FixExecutionAdapter<T> {
    fn capabilities(&self) -> VenueCapabilities {
        VenueCapabilities {
            venue_id: VenueId(401),
            supports_amend: true,
            supports_multi_leg_options: true,
            supports_cancel_on_disconnect: true,
            supports_post_only: true,
        }
    }

    fn health(&self) -> ConnectionHealth {
        if !self.transport.is_connected() {
            ConnectionHealth::Disconnected
        } else if self.session_state == FixSessionState::RecoveryAwaitingResend {
            ConnectionHealth::Degraded
        } else {
            ConnectionHealth::Healthy
        }
    }

    fn submit_order(&mut self, order: &Order) -> Result<Option<VenueOrderId>> {
        let seq = self.next_out_seq();
        let hdr = FixSessionHeader {
            begin_string: self.begin_string.as_bytes(),
            sender_comp_id: self.sender_comp_id.as_bytes(),
            target_comp_id: self.target_comp_id.as_bytes(),
            msg_seq_num: seq,
            sending_time_utc: b"20261221-12:00:00.000",
        };
        let limit_price = match order.order_type {
            OrderType::Market | OrderType::MidpointPeg { limit_cap: None } => None,
            OrderType::Limit { limit_price }
            | OrderType::MidpointPeg {
                limit_cap: Some(limit_price),
            } => Some((limit_price, self.tick_scale.decimals())),
        };
        let (sym_buf, sym_len) = order.symbol.decode_ascii();
        let nos = FixNewOrderSingle {
            cl_ord_id: order.client_order_id,
            symbol: &sym_buf[..sym_len],
            side: order.side,
            qty: order.original_qty,
            limit_price,
            tif: order.tif,
        };
        let mut buf = [0_u8; 512];
        let n = encode_fix_new_order_single(&hdr, &nos, &mut buf)?;
        self.transport.send_bytes(&buf[..n])?;
        self.working_orders
            .insert(order.client_order_id, (order.symbol, order.side));
        Ok(None)
    }

    fn cancel_order(&mut self, client_order_id: ClientOrderId) -> Result<()> {
        let Some(&(sym, side)) = self.working_orders.get(&client_order_id) else {
            return Err(Error::invalid(
                "fix.orig_cl_ord_id",
                "cannot encode FIX OrderCancelRequest for unknown ClientOrderId",
            ));
        };
        let seq = self.next_out_seq();
        let hdr = FixSessionHeader {
            begin_string: self.begin_string.as_bytes(),
            sender_comp_id: self.sender_comp_id.as_bytes(),
            target_comp_id: self.target_comp_id.as_bytes(),
            msg_seq_num: seq,
            sending_time_utc: b"20261221-12:00:00.000",
        };
        let (sym_buf, sym_len) = sym.decode_ascii();
        let req = FixCancelRequest {
            cancel_cl_ord_id: ClientOrderId(client_order_id.0.saturating_add(1_000_000)),
            orig_cl_ord_id: client_order_id,
            symbol: &sym_buf[..sym_len],
            side,
        };
        let mut buf = [0_u8; 512];
        let n = encode_fix_cancel_request(&hdr, &req, &mut buf)?;
        self.transport.send_bytes(&buf[..n])
    }

    fn poll_execution_report(&mut self) -> Result<Option<LiveExecutionReport>> {
        let Some(raw) = self.transport.recv_bytes()? else {
            return Ok(None);
        };
        let mut cursor = FixTagCursor::new(&raw);
        let mut msg_type: Option<&[u8]> = None;
        let mut inbound_seq: Option<u64> = None;
        let mut new_seq_no: Option<u64> = None;
        let mut test_req_id: Option<Vec<u8>> = None;
        let mut ord_status: Option<u8> = None;
        let mut cl_ord_id = 0_u64;
        let mut venue_id = 0_u64;
        let mut sym_bytes: Option<&[u8]> = None;
        let mut side = Side::Buy;
        let mut last_px = PriceTicks::ZERO;
        let mut last_qty = LotQty::ZERO;

        while let Some(field) = cursor.next_field()? {
            match field.tag {
                34 => {
                    inbound_seq = std::str::from_utf8(field.value)
                        .ok()
                        .and_then(|s| s.parse().ok());
                }
                35 => msg_type = Some(field.value),
                36 => {
                    new_seq_no = std::str::from_utf8(field.value)
                        .ok()
                        .and_then(|s| s.parse().ok());
                }
                112 => test_req_id = Some(field.value.to_vec()),
                39 if !field.value.is_empty() => ord_status = Some(field.value[0]),
                11 => {
                    cl_ord_id = std::str::from_utf8(field.value)
                        .ok()
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(0);
                }
                37 => {
                    venue_id = std::str::from_utf8(field.value)
                        .ok()
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(0);
                }
                55 => sym_bytes = Some(field.value),
                54 => {
                    if field.value == b"2" {
                        side = Side::Sell;
                    }
                }
                31 => {
                    last_px = PriceTicks(parse_fix_decimal_scaled(
                        field.value,
                        self.tick_scale.decimals(),
                    )?);
                }
                32 => {
                    last_qty = LotQty(parse_fix_decimal_scaled(field.value, 0)?);
                }
                _ => {}
            }
        }

        if msg_type == Some(b"4") {
            if let Some(target_seq) = new_seq_no {
                self.expected_inbound_seq = self.expected_inbound_seq.max(target_seq);
                if self.session_state == FixSessionState::RecoveryAwaitingResend {
                    self.session_state = FixSessionState::Active;
                }
            }
            return Ok(None);
        }

        if let Some(seq) = inbound_seq {
            if seq > self.expected_inbound_seq {
                let gap_start = self.expected_inbound_seq;
                self.send_resend_request(gap_start, 0)?;
                return Ok(None);
            }
            if seq == self.expected_inbound_seq {
                self.expected_inbound_seq = seq.saturating_add(1);
                if self.session_state == FixSessionState::RecoveryAwaitingResend {
                    self.session_state = FixSessionState::Active;
                }
            }
        }

        match msg_type {
            Some(b"A") => {
                self.session_state = FixSessionState::Active;
                return Ok(None);
            }
            Some(b"5") => {
                self.session_state = FixSessionState::LoggedOut;
                return Ok(None);
            }
            Some(b"1") => {
                self.send_heartbeat(test_req_id.as_deref())?;
                return Ok(None);
            }
            Some(b"8") => {}
            _ => return Ok(None),
        }

        let cid = ClientOrderId(cl_ord_id);
        let vid = VenueOrderId(venue_id);
        match ord_status {
            Some(b'0') => Ok(Some(LiveExecutionReport::Accepted {
                client_order_id: cid,
                venue_order_id: vid,
                timestamp_ns: UnixNanos(0),
            })),
            Some(b'1' | b'2') => {
                let sym_str = sym_bytes
                    .and_then(|b| std::str::from_utf8(b).ok())
                    .unwrap_or("UNKN");
                let sym = SymbolId::new(sym_str)?;
                if ord_status == Some(b'2') {
                    self.working_orders.remove(&cid);
                }
                Ok(Some(LiveExecutionReport::Filled {
                    client_order_id: cid,
                    venue_order_id: vid,
                    symbol: sym,
                    side,
                    fill_price: last_px,
                    fill_qty: last_qty,
                    role: LiquidityRole::Taker,
                    timestamp_ns: UnixNanos(0),
                }))
            }
            Some(b'4') => {
                self.working_orders.remove(&cid);
                Ok(Some(LiveExecutionReport::Canceled {
                    client_order_id: cid,
                    timestamp_ns: UnixNanos(0),
                }))
            }
            Some(b'8') => {
                self.working_orders.remove(&cid);
                Ok(Some(LiveExecutionReport::Rejected {
                    client_order_id: cid,
                    reason: String::from("FIX_ORD_STATUS_REJECTED"),
                    timestamp_ns: UnixNanos(0),
                }))
            }
            _ => Ok(None),
        }
    }

    fn cancel_all_on_disconnect(&mut self) -> Result<usize> {
        let active: Vec<ClientOrderId> = self.working_orders.keys().copied().collect();
        let n = active.len();
        for cid in active {
            self.cancel_order(cid)?;
        }
        Ok(n)
    }
}
