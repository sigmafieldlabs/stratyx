//! Interactive Brokers (`TWS / IB Gateway` NUL-delimited wire protocol & `BAG` multi-leg combos)
//! public BYOK adapter (`AD03`).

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
}

impl<T: WireTransport> IbkrTwsAdapter<T> {
    /// Creates an [`IbkrTwsAdapter`].
    #[must_use]
    pub const fn new(config: AdapterEndpointConfig, transport: T, tick_scale: TickScale) -> Self {
        Self {
            config,
            transport,
            tick_scale,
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
        let wire = encode_ibkr_tws_fields(&tokens);
        self.transport.send_bytes(&wire)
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
        // REQ_MKT_DEPTH = "10"
        let sym_s = symbol.to_string();
        let wire = encode_ibkr_tws_fields(&["10", "1", &sym_s, "STK", "SMART", "USD"]);
        self.transport.send_bytes(&wire)
    }

    fn poll_next_event(&mut self) -> Result<Option<BookEvent>> {
        let Some(raw) = self.transport.recv_bytes()? else {
            return Ok(None);
        };
        let fields = decode_ibkr_tws_fields(&raw)?;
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
        let sym_s = order.symbol.to_string();
        let wire = encode_ibkr_tws_fields(&[
            "3", &cid_s, &sym_s, "STK", "SMART", "USD", action, &qty_s, ord_type, &px_s,
        ]);
        self.transport.send_bytes(&wire)?;
        Ok(None)
    }

    fn cancel_order(&mut self, client_order_id: ClientOrderId) -> Result<()> {
        let cid_s = client_order_id.0.to_string();
        let wire = encode_ibkr_tws_fields(&["4", &cid_s]);
        self.transport.send_bytes(&wire)
    }

    fn poll_execution_report(&mut self) -> Result<Option<LiveExecutionReport>> {
        let Some(raw) = self.transport.recv_bytes()? else {
            return Ok(None);
        };
        let fields = decode_ibkr_tws_fields(&raw)?;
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
        let wire = encode_ibkr_tws_fields(&["58", "1"]);
        self.transport.send_bytes(&wire)?;
        Ok(1)
    }
}
