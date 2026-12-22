//! Databento (`DBN` Market-By-Order `MBO` Live & Historical) public BYOK adapter (`AD01`).

use std::collections::BTreeMap;

use stratyx_book::BookEvent;
use stratyx_core::{Result, SymbolId};
use stratyx_data::DbnMboRecord;
use stratyx_live::{ConnectionHealth, MarketDataFeed};

use crate::AdapterEndpointConfig;
use crate::signing::sign_databento_cram_response;
use crate::transport::WireTransport;

/// Public BYOK Databento Live Subscription Gateway (`LSG`) & `DBN` `MBO` stream normalizer (`AD01`).
#[derive(Debug)]
pub struct DatabentoAdapter<T: WireTransport> {
    config: AdapterEndpointConfig,
    transport: T,
    tick_1e9: i64,
    default_symbol: SymbolId,
    instrument_map: BTreeMap<u32, SymbolId>,
}

impl<T: WireTransport> DatabentoAdapter<T> {
    /// Creates a [`DatabentoAdapter`] normalizing fixed-point $10^{-9}$ `DBN` prices by `tick_1e9`.
    #[must_use]
    pub fn new(
        config: AdapterEndpointConfig,
        transport: T,
        default_symbol: SymbolId,
        tick_1e9: i64,
    ) -> Self {
        Self {
            config,
            transport,
            tick_1e9: tick_1e9.max(1),
            default_symbol,
            instrument_map: BTreeMap::new(),
        }
    }

    /// Endpoint configuration bound to this connector.
    #[must_use]
    pub const fn endpoint_config(&self) -> &AdapterEndpointConfig {
        &self.config
    }

    /// Registers a numeric Databento `instrument_id -> SymbolId` symbology mapping.
    pub fn register_instrument_id(&mut self, instrument_id: u32, symbol: SymbolId) {
        self.instrument_map.insert(instrument_id, symbol);
    }

    /// Completes Databento Live Subscription Gateway (`LSG`) CRAM challenge-response authentication.
    ///
    /// # Errors
    ///
    /// Propagates CRAM SHA-256 signing or wire transmission errors.
    pub fn authenticate_cram(
        &mut self,
        cram_challenge: &str,
        api_key: &str,
        dataset: &str,
    ) -> Result<()> {
        let line = sign_databento_cram_response(api_key, cram_challenge, dataset)?;
        self.transport.send_text(&line)
    }

    /// Subscribes to any Databento schema (`"mbo"`, `"mbp-10"`, `"tbbo"`, `"trades"`, `"ohlcv-1s"`).
    ///
    /// # Errors
    ///
    /// Propagates wire send errors.
    pub fn subscribe_schema(&mut self, schema: &str, symbols_csv: &str) -> Result<()> {
        let frame = format!("schema={schema}|stype_in=raw_symbol|symbols={symbols_csv}\nstart=0\n");
        self.transport.send_text(&frame)
    }

    /// Immutable access to the underlying wire transport.
    #[must_use]
    pub const fn transport(&self) -> &T {
        &self.transport
    }

    /// Mutable access to the underlying wire transport.
    pub fn transport_mut(&mut self) -> &mut T {
        &mut self.transport
    }
}

impl<T: WireTransport> MarketDataFeed for DatabentoAdapter<T> {
    fn health(&self) -> ConnectionHealth {
        if self.transport.is_connected() {
            ConnectionHealth::Healthy
        } else {
            ConnectionHealth::Disconnected
        }
    }

    fn subscribe_book(&mut self, symbol: SymbolId) -> Result<()> {
        let frame = format!("schema=mbo|stype_in=raw_symbol|symbols={symbol}\nstart=0\n");
        self.transport.send_text(&frame)
    }

    fn poll_next_event(&mut self) -> Result<Option<BookEvent>> {
        while let Some(raw) = self.transport.recv_bytes()? {
            let rec = DbnMboRecord::decode(&raw)?;
            let sym = self
                .instrument_map
                .get(&rec.instrument_id)
                .copied()
                .unwrap_or(self.default_symbol);
            if let Some(ev) = rec.to_book_event(sym, self.tick_1e9) {
                return Ok(Some(ev));
            }
        }
        Ok(None)
    }
}
