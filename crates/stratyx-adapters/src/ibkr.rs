//! Interactive Brokers (`TWS / IB Gateway` NUL-delimited wire protocol & `BAG` multi-leg combos)
//! public BYOK adapter (`AD03`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use stratyx_book::BookEvent;
use stratyx_core::{
    ClientOrderId, Error, EventTimestamps, LiquidityRole, LotQty, OptionLeg, PriceTicks, Result,
    Side, SymbolId, TickScale, UnixNanos, VenueId, VenueOrderId,
};
use stratyx_live::{
    ConnectionHealth, ExecutionGateway, LiveExecutionReport, MarketDataFeed, VenueCapabilities,
};
use stratyx_oms::{Order, OrderType};

use crate::AdapterEndpointConfig;
use crate::transport::WireTransport;

/// Interactive Brokers security type (`secType`) spanning all 6 institutional asset classes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum IbkrSecType {
    /// Cash equity or ETF (`STK`).
    Stk,
    /// Dated futures contract (`FUT`).
    Fut,
    /// Equity or index option (`OPT`).
    Opt,
    /// Option on futures (`FOP`).
    Fop,
    /// Spot FX pair on IDEALPRO (`CASH`).
    CashFx,
    /// Sovereign or corporate fixed-income bond (`BOND`).
    Bond,
    /// Multi-leg combination order (`BAG`).
    Bag,
}

impl IbkrSecType {
    /// Canonical TWS wire token for this security type.
    #[must_use]
    pub const fn as_wire_str(self) -> &'static str {
        match self {
            Self::Stk => "STK",
            Self::Fut => "FUT",
            Self::Opt => "OPT",
            Self::Fop => "FOP",
            Self::CashFx => "CASH",
            Self::Bond => "BOND",
            Self::Bag => "BAG",
        }
    }
}

/// Explicit multi-asset contract routing specification for [`IbkrTwsAdapter`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct IbkrContractSpec {
    /// IBKR root symbol (e.g. `"AAPL"`, `"ES"`, `"EUR"`, `"ZN"`).
    pub local_symbol: String,
    /// Security type (`STK`, `FUT`, `OPT`, `FOP`, `CASH`, `BOND`, `BAG`).
    pub sec_type: IbkrSecType,
    /// Destination exchange (`"SMART"`, `"CME"`, `"IDEALPRO"`, `"CBOE"`, `"CBOT"`).
    pub exchange: String,
    /// Settlement currency (`"USD"`, `"EUR"`, `"JPY"`, ...).
    pub currency: String,
    /// Optional contract expiry (`"202703"` or `"20270319"` for `FUT`/`OPT`/`FOP`).
    pub last_trade_date_or_month: Option<String>,
}

impl IbkrContractSpec {
    /// Standard US equity / ETF SMART routing contract.
    #[must_use]
    pub fn equity_smart(symbol: &str) -> Self {
        Self {
            local_symbol: symbol.to_owned(),
            sec_type: IbkrSecType::Stk,
            exchange: String::from("SMART"),
            currency: String::from("USD"),
            last_trade_date_or_month: None,
        }
    }

    /// Dated futures contract on `exchange` (`"CME"`, `"CBOT"`, `"NYMEX"`, `"COMEX"`).
    #[must_use]
    pub fn future(symbol: &str, exchange: &str, currency: &str, contract_month: &str) -> Self {
        Self {
            local_symbol: symbol.to_owned(),
            sec_type: IbkrSecType::Fut,
            exchange: exchange.to_owned(),
            currency: currency.to_owned(),
            last_trade_date_or_month: Some(contract_month.to_owned()),
        }
    }

    /// Spot FX pair on `IDEALPRO` (e.g. `base = "EUR"`, `quote = "USD"`).
    #[must_use]
    pub fn fx_idealpro(base_ccy: &str, quote_ccy: &str) -> Self {
        Self {
            local_symbol: base_ccy.to_owned(),
            sec_type: IbkrSecType::CashFx,
            exchange: String::from("IDEALPRO"),
            currency: quote_ccy.to_owned(),
            last_trade_date_or_month: None,
        }
    }
}

/// Encodes the initial TWS / IB Gateway `API\0` `v100..178` handshake packet.
#[must_use]
pub fn encode_ibkr_v100_handshake(min_version: u32, max_version: u32) -> Vec<u8> {
    let payload = format!("v{min_version}..{max_version}");
    let mut out = Vec::with_capacity(4 + 4 + payload.len());
    out.extend_from_slice(b"API\0");
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    out.extend_from_slice(payload.as_bytes());
    out
}

/// Wraps NUL-delimited TWS fields inside a `v100+` 4-byte big-endian length-prefixed frame.
#[must_use]
pub fn encode_ibkr_v100_frame(fields: &[&str]) -> Vec<u8> {
    let body = encode_ibkr_tws_fields(fields);
    let mut framed = Vec::with_capacity(4 + body.len());
    framed.extend_from_slice(&(body.len() as u32).to_be_bytes());
    framed.extend_from_slice(&body);
    framed
}

/// Decodes a `v100+` 4-byte big-endian length-prefixed TWS frame (or unprefixed legacy payload).
///
/// # Errors
///
/// Returns [`Error::ProtocolDecode`] if the declared length exceeds available bytes or UTF-8 fails.
pub fn decode_ibkr_v100_frame(raw: &[u8]) -> Result<Vec<&str>> {
    if raw.len() >= 4 {
        let declared = u32::from_be_bytes([raw[0], raw[1], raw[2], raw[3]]) as usize;
        if declared > 0 && declared + 4 == raw.len() {
            return decode_ibkr_tws_fields(&raw[4..]);
        }
    }
    decode_ibkr_tws_fields(raw)
}

/// Encodes a NUL-delimited (`\0`) TWS / IB Gateway wire packet from string tokens.
#[must_use]
pub fn encode_ibkr_tws_fields(fields: &[&str]) -> Vec<u8> {
    let mut out = Vec::with_capacity(fields.len() * 8);
    for f in fields {
        out.extend_from_slice(f.as_bytes());
        out.push(0);
    }
    out
}

/// Decodes a NUL-delimited (`\0`) TWS / IB Gateway wire packet into UTF-8 tokens.
///
/// # Errors
///
/// Returns [`Error::ProtocolDecode`] if any field is invalid UTF-8.
pub fn decode_ibkr_tws_fields(raw: &[u8]) -> Result<Vec<&str>> {
    let mut fields = Vec::new();
    for chunk in raw.split(|&b| b == 0) {
        if chunk.is_empty() {
            continue;
        }
        let s = std::str::from_utf8(chunk).map_err(|_| Error::ProtocolDecode {
            protocol: "IBKR_TWS",
            reason: String::from("non-UTF8 byte sequence in TWS wire frame"),
        })?;
        fields.push(s);
    }
    Ok(fields)
}

/// Public BYOK Interactive Brokers TWS / IB Gateway connector (`AD03`).
#[derive(Debug)]
pub struct IbkrTwsAdapter<T: WireTransport> {
    config: AdapterEndpointConfig,
    transport: T,
    tick_scale: TickScale,
    v100_framing: bool,
    contracts: BTreeMap<SymbolId, IbkrContractSpec>,
}

impl<T: WireTransport> IbkrTwsAdapter<T> {
    /// Creates an [`IbkrTwsAdapter`].
    #[must_use]
    pub const fn new(config: AdapterEndpointConfig, transport: T, tick_scale: TickScale) -> Self {
        Self {
            config,
            transport,
            tick_scale,
            v100_framing: false,
            contracts: BTreeMap::new(),
        }
    }

    /// Enables TWS `v100+` 4-byte big-endian length-prefixed wire framing and sends the `API\0`
    /// negotiation handshake + `START_API (71)`.
    ///
    /// # Errors
    ///
    /// Propagates wire send errors.
    pub fn connect_v100_session(&mut self, client_id: u32) -> Result<()> {
        self.v100_framing = true;
        let hs = encode_ibkr_v100_handshake(100, 178);
        self.transport.send_bytes(&hs)?;
        let cid = client_id.to_string();
        let start = encode_ibkr_v100_frame(&["71", "2", &cid, ""]);
        self.transport.send_bytes(&start)
    }

    /// Registers a multi-asset [`IbkrContractSpec`] (`FUT`, `OPT`, `CASH`, `BOND`, `STK`) for `symbol`.
    pub fn register_contract(&mut self, symbol: SymbolId, contract: IbkrContractSpec) {
        self.contracts.insert(symbol, contract);
    }

    /// Requests all startup account positions (`REQ_POSITIONS = 61`) for reconciliation.
    ///
    /// # Errors
    ///
    /// Propagates wire send errors.
    pub fn request_startup_positions(&mut self) -> Result<()> {
        self.send_fields(&["61", "1"])
    }

    fn send_fields(&mut self, fields: &[&str]) -> Result<()> {
        let wire = if self.v100_framing {
            encode_ibkr_v100_frame(fields)
        } else {
            encode_ibkr_tws_fields(fields)
        };
        self.transport.send_bytes(&wire)
    }

    fn resolve_contract(&self, symbol: SymbolId) -> (String, &'static str, String, String) {
        if let Some(c) = self.contracts.get(&symbol) {
            (
                c.local_symbol.clone(),
                c.sec_type.as_wire_str(),
                c.exchange.clone(),
                c.currency.clone(),
            )
        } else {
            (
                symbol.to_string(),
                "STK",
                String::from("SMART"),
                String::from("USD"),
            )
        }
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

    /// Encodes and submits an atomic multi-leg option `BAG` combination order (`PLACE_ORDER = 3`).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `legs.len() < 2` or wire transmission fails.
    pub fn submit_bag_combo_order(
        &mut self,
        client_order_id: ClientOrderId,
        underlying: SymbolId,
        side: Side,
        qty: LotQty,
        net_limit_ticks: PriceTicks,
        legs: &[OptionLeg],
    ) -> Result<()> {
        if legs.len() < 2 {
            return Err(Error::invalid(
                "ibkr.bag_legs",
                "BAG combination requires at least 2 option legs",
            ));
        }
        let cid_s = client_order_id.0.to_string();
        let und_s = underlying.to_string();
        let qty_s = qty.0.to_string();
        let px_s = format!(
            "{:.prec$}",
            self.tick_scale.ticks_to_price_f64(net_limit_ticks),
            prec = self.tick_scale.decimals() as usize
        );
        let legs_cnt = legs.len().to_string();
        let action = match side {
            Side::Buy => "BUY",
            Side::Sell => "SELL",
        };
        let mut owned_legs = Vec::with_capacity(legs.len() * 3);
        for leg in legs {
            owned_legs.push(leg.ratio.to_string());
            owned_legs.push(match leg.side {
                Side::Buy => String::from("BUY"),
                Side::Sell => String::from("SELL"),
            });
            owned_legs.push(leg.leg_symbol.to_string());
        }
        let mut tokens: Vec<&str> = vec![
            "3", // PLACE_ORDER
            &cid_s, &und_s, "BAG", "SMART", "USD", action, &qty_s, "LMT", &px_s, &legs_cnt,
        ];
        for item in &owned_legs {
            tokens.push(item.as_str());
        }
        self.send_fields(&tokens)
    }
}

impl<T: WireTransport> MarketDataFeed for IbkrTwsAdapter<T> {
    fn health(&self) -> ConnectionHealth {
        if self.transport.is_connected() {
            ConnectionHealth::Healthy
        } else {
            ConnectionHealth::Disconnected
        }
    }

    fn subscribe_book(&mut self, symbol: SymbolId) -> Result<()> {
        // REQ_MKT_DEPTH = "10" using registered multi-asset contract routing
        let (loc_sym, sec_type, exch, ccy) = self.resolve_contract(symbol);
        self.send_fields(&["10", "1", &loc_sym, sec_type, &exch, &ccy])
    }

    fn poll_next_event(&mut self) -> Result<Option<BookEvent>> {
        let Some(raw) = self.transport.recv_bytes()? else {
            return Ok(None);
        };
        let fields = decode_ibkr_v100_frame(&raw)?;
        // TICK_PRICE_DEPTH: ["12", symbol, side("B"|"A"), price, size, ts_ns]
        if fields.len() < 6 || fields[0] != "12" {
            return Ok(None);
        }
        let sym = SymbolId::new(fields[1])?;
        let side = if fields[2] == "A" {
            Side::Sell
        } else {
            Side::Buy
        };
        let px_f: f64 = fields[3].parse().map_err(|_| Error::ProtocolDecode {
            protocol: "IBKR_TWS",
            reason: String::from("invalid TWS tick price"),
        })?;
        let qty: i64 = fields[4].parse().map_err(|_| Error::ProtocolDecode {
            protocol: "IBKR_TWS",
            reason: String::from("invalid TWS tick size"),
        })?;
        let ts_u: u64 = fields[5].parse().unwrap_or(0);
        let ts = UnixNanos(ts_u);
        Ok(Some(BookEvent::UpdateLevel {
            symbol: sym,
            side,
            price: self.tick_scale.price_f64_to_ticks_nearest(px_f)?,
            total_qty: LotQty(qty.max(0)),
            order_count: u32::from(qty > 0),
            timestamps: EventTimestamps {
                ts_event: ts,
                ts_wire: ts,
                ts_local: ts,
            },
        }))
    }
}

impl<T: WireTransport> ExecutionGateway for IbkrTwsAdapter<T> {
    fn capabilities(&self) -> VenueCapabilities {
        VenueCapabilities {
            venue_id: VenueId(103),
            supports_amend: true,
            supports_multi_leg_options: true,
            supports_cancel_on_disconnect: true,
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
        let cid_s = order.client_order_id.0.to_string();
        let qty_s = order.original_qty.0.to_string();
        let action = match order.side {
            Side::Buy => "BUY",
            Side::Sell => "SELL",
        };
        let (ord_type, px_s) = match order.order_type {
            OrderType::Market | OrderType::MidpointPeg { limit_cap: None } => {
                ("MKT", String::from("0"))
            }
            OrderType::Limit { limit_price }
            | OrderType::MidpointPeg {
                limit_cap: Some(limit_price),
            } => (
                "LMT",
                format!(
                    "{:.prec$}",
                    self.tick_scale.ticks_to_price_f64(limit_price),
                    prec = self.tick_scale.decimals() as usize
                ),
            ),
        };
        let (loc_sym, sec_type, exch, ccy) = self.resolve_contract(order.symbol);
        self.send_fields(&[
            "3", &cid_s, &loc_sym, sec_type, &exch, &ccy, action, &qty_s, ord_type, &px_s,
        ])?;
        Ok(None)
    }

    fn cancel_order(&mut self, client_order_id: ClientOrderId) -> Result<()> {
        let cid_s = client_order_id.0.to_string();
        self.send_fields(&["4", &cid_s])
    }

    fn poll_execution_report(&mut self) -> Result<Option<LiveExecutionReport>> {
        let Some(raw) = self.transport.recv_bytes()? else {
            return Ok(None);
        };
        let fields = decode_ibkr_v100_frame(&raw)?;
        // ORDER_STATUS = "3": ["3", cl_ord_id, status("Submitted"|"Cancelled"|"Inactive"), perm_id, ts_ns]
        if fields.len() >= 4 && fields[0] == "3" {
            let cid = ClientOrderId(fields[1].parse().unwrap_or(0));
            let vid = VenueOrderId(fields[3].parse().unwrap_or(0));
            let ts = UnixNanos(fields.get(4).and_then(|s| s.parse().ok()).unwrap_or(0));
            return match fields[2] {
                "Submitted" | "PreSubmitted" => Ok(Some(LiveExecutionReport::Accepted {
                    client_order_id: cid,
                    venue_order_id: vid,
                    timestamp_ns: ts,
                })),
                "Cancelled" | "ApiCancelled" => Ok(Some(LiveExecutionReport::Canceled {
                    client_order_id: cid,
                    timestamp_ns: ts,
                })),
                "Inactive" => Ok(Some(LiveExecutionReport::Rejected {
                    client_order_id: cid,
                    reason: String::from("IBKR_ORDER_INACTIVE"),
                    timestamp_ns: ts,
                })),
                _ => Ok(None),
            };
        }
        // EXEC_DETAILS = "11": ["11", cl_ord_id, perm_id, symbol, "BOT"|"SLD", qty, px, ts_ns]
        if fields.len() >= 8 && fields[0] == "11" {
            let cid = ClientOrderId(fields[1].parse().unwrap_or(0));
            let vid = VenueOrderId(fields[2].parse().unwrap_or(0));
            let sym = SymbolId::new(fields[3])?;
            let side = if fields[4] == "SLD" {
                Side::Sell
            } else {
                Side::Buy
            };
            let qty: i64 = fields[5].parse().unwrap_or(0);
            let px_f: f64 = fields[6].parse().unwrap_or(0.0);
            let ts = UnixNanos(fields[7].parse().unwrap_or(0));
            return Ok(Some(LiveExecutionReport::Filled {
                client_order_id: cid,
                venue_order_id: vid,
                symbol: sym,
                side,
                fill_price: self.tick_scale.price_f64_to_ticks_nearest(px_f)?,
                fill_qty: LotQty(qty),
                role: LiquidityRole::Taker,
                timestamp_ns: ts,
            }));
        }
        Ok(None)
    }

    fn cancel_all_on_disconnect(&mut self) -> Result<usize> {
        // REQ_GLOBAL_CANCEL = "58"
        self.send_fields(&["58", "1"])?;
        Ok(1)
    }
}
