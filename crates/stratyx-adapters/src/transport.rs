//! Pluggable wire transport abstraction (`WireTransport`) and deterministic in-memory
//! [`LoopbackWireTransport`] for offline protocol certification and BYOK host socket injection.

use std::collections::VecDeque;

use stratyx_core::{Error, Result};

/// Frame-oriented WebSocket / TCP / FIX wire transport injected into public BYOK venue adapters.
pub trait WireTransport {
    /// Returns `true` when the underlying socket or loopback channel is connected.
    fn is_connected(&self) -> bool;

    /// Transmits a UTF-8 JSON or control text frame.
    ///
    /// # Errors
    ///
    /// Returns an error if the transport is disconnected or write I/O fails.
    fn send_text(&mut self, payload: &str) -> Result<()>;

    /// Polls the next inbound UTF-8 text frame without blocking.
    ///
    /// # Errors
    ///
    /// Returns an error if read I/O fails.
    fn recv_text(&mut self) -> Result<Option<String>>;

    /// Transmits a raw binary frame (`DBN`, `FIX`, `SBE`, `ITCH`, or `TWS` NUL-delimited bytes).
    ///
    /// # Errors
    ///
    /// Returns an error if the transport is disconnected or write I/O fails.
    fn send_bytes(&mut self, payload: &[u8]) -> Result<()>;

    /// Polls the next inbound binary frame without blocking.
    ///
    /// # Errors
    ///
    /// Returns an error if read I/O fails.
    fn recv_bytes(&mut self) -> Result<Option<Vec<u8>>>;
}

/// Deterministic in-memory [`WireTransport`] for offline exchange payload replay and unit tests.
#[derive(Debug, Clone, Default)]
pub struct LoopbackWireTransport {
    connected: bool,
    outbound_text: VecDeque<String>,
    inbound_text: VecDeque<String>,
    outbound_bytes: VecDeque<Vec<u8>>,
    inbound_bytes: VecDeque<Vec<u8>>,
}

impl LoopbackWireTransport {
    /// Creates a connected [`LoopbackWireTransport`].
    #[must_use]
    pub fn connected() -> Self {
        Self {
            connected: true,
            ..Self::default()
        }
    }

    /// Updates simulated socket connectivity state.
    pub fn set_connected(&mut self, connected: bool) {
        self.connected = connected;
    }

    /// Enqueues a simulated inbound text message from the venue.
    pub fn push_inbound_text(&mut self, text: impl Into<String>) {
        self.inbound_text.push_back(text.into());
    }

    /// Enqueues a simulated inbound binary message from the venue.
    pub fn push_inbound_bytes(&mut self, bytes: impl Into<Vec<u8>>) {
        self.inbound_bytes.push_back(bytes.into());
    }

    /// Drains all outbound text frames sent by the adapter.
    pub fn drain_outbound_text(&mut self) -> Vec<String> {
        self.outbound_text.drain(..).collect()
    }

    /// Drains all outbound binary frames sent by the adapter.
    pub fn drain_outbound_bytes(&mut self) -> Vec<Vec<u8>> {
        self.outbound_bytes.drain(..).collect()
    }
}

impl WireTransport for LoopbackWireTransport {
    fn is_connected(&self) -> bool {
        self.connected
    }

    fn send_text(&mut self, payload: &str) -> Result<()> {
        if !self.connected {
            return Err(Error::invalid("transport", "wire transport disconnected"));
        }
        self.outbound_text.push_back(payload.to_owned());
        Ok(())
    }

    fn recv_text(&mut self) -> Result<Option<String>> {
        Ok(self.inbound_text.pop_front())
    }

    fn send_bytes(&mut self, payload: &[u8]) -> Result<()> {
        if !self.connected {
            return Err(Error::invalid("transport", "wire transport disconnected"));
        }
        self.outbound_bytes.push_back(payload.to_vec());
        Ok(())
    }

    fn recv_bytes(&mut self) -> Result<Option<Vec<u8>>> {
        Ok(self.inbound_bytes.pop_front())
    }
}
