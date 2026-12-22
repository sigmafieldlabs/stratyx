//! In-memory `PaperVenueGateway` implementing identical [`MarketDataFeed`] and [`ExecutionGateway`]
//! traits over `stratyx-book` [`L3SlabBook`] + [`MatchingEngine`] + `STRX` binary event journal (`LV01`).

use std::collections::{BTreeMap, VecDeque};

use stratyx_book::{
    BookEvent, IncomingOrder, L3BookCapacity, L3SlabBook, MatchFill, MatchingAlgorithm,
    MatchingEngine, TopOfBook,
};
use stratyx_core::{
    ClientOrderId, Error, LiquidityRole, LotQty, Result, SymbolId, UnixNanos, VenueId, VenueOrderId,
};
use stratyx_oms::{Order, OrderType};
use stratyx_wire::append_journal_frame;

use crate::gateway::{
    ConnectionHealth, ExecutionGateway, LiveExecutionReport, MarketDataFeed, VenueCapabilities,
};

/// Live paper-trading exchange gateway matching orders against a real-time [`L3SlabBook`] and
/// journaling every event in `STRX` binary format.
#[derive(Debug)]
pub struct PaperVenueGateway {
    venue_id: VenueId,
    symbol: SymbolId,
    health: ConnectionHealth,
    book: L3SlabBook,
    matcher: MatchingEngine,
    next_venue_id: u64,
    next_journal_seq: u64,
    feed_queue: VecDeque<BookEvent>,
    exec_reports: VecDeque<LiveExecutionReport>,
    client_to_venue: BTreeMap<ClientOrderId, VenueOrderId>,
    venue_to_client: BTreeMap<VenueOrderId, ClientOrderId>,
    journal: Vec<u8>,
}

impl PaperVenueGateway {
    /// Creates a healthy [`PaperVenueGateway`] for `symbol` on `venue_id`.
    ///
    /// # Errors
    ///
    /// Propagates [`L3SlabBook`] capacity validation errors.
    pub fn new(venue_id: VenueId, symbol: SymbolId, algorithm: MatchingAlgorithm) -> Result<Self> {
        let book = L3SlabBook::with_capacity(symbol, L3BookCapacity::default())?;
        Ok(Self {
            venue_id,
            symbol,
            health: ConnectionHealth::Healthy,
            book,
            matcher: MatchingEngine::with_capacity(algorithm, 128),
            next_venue_id: 900_000,
            next_journal_seq: 1,
            feed_queue: VecDeque::new(),
            exec_reports: VecDeque::new(),
            client_to_venue: BTreeMap::new(),
            venue_to_client: BTreeMap::new(),
            journal: Vec::with_capacity(4096),
        })
    }

    /// Current top-of-book on the paper exchange.
    #[must_use]
    pub fn top_of_book(&self) -> Option<TopOfBook> {
        self.book.top_of_book()
    }

    /// Raw `STRX` binary journal bytes recorded by this paper venue.
    #[must_use]
    pub fn journal_bytes(&self) -> &[u8] {
        &self.journal
    }

    /// Injects an external live market [`BookEvent`] into both the paper exchange book and the
    /// outbound [`MarketDataFeed`] queue.
    ///
    /// # Errors
    ///
    /// Propagates [`L3SlabBook`] or journal serialization errors.
    pub fn push_market_event(&mut self, event: BookEvent, now_ns: UnixNanos) -> Result<()> {
        self.book.apply_event(&event)?;
        self.record_journal(1, now_ns, b"MKT_EVENT")?;
        self.feed_queue.push_back(event);
        Ok(())
    }

    fn record_journal(&mut self, kind: u16, ts: UnixNanos, payload: &[u8]) -> Result<()> {
        let seq = self.next_journal_seq;
        self.next_journal_seq = self.next_journal_seq.saturating_add(1);
        let mut frame = [0_u8; 96];
        let n = append_journal_frame(&mut frame, kind, seq, ts, payload)?;
        self.journal.extend_from_slice(&frame[..n]);
        Ok(())
    }
}

impl MarketDataFeed for PaperVenueGateway {
    fn health(&self) -> ConnectionHealth {
        self.health
    }

    fn subscribe_book(&mut self, symbol: SymbolId) -> Result<()> {
        if symbol != self.symbol {
            return Err(Error::invalid(
                "paper_venue.symbol",
                "requested symbol does not match paper venue book symbol",
            ));
        }
        Ok(())
    }

    fn poll_next_event(&mut self) -> Result<Option<BookEvent>> {
        Ok(self.feed_queue.pop_front())
    }
}

impl ExecutionGateway for PaperVenueGateway {
    fn capabilities(&self) -> VenueCapabilities {
        VenueCapabilities {
            venue_id: self.venue_id,
            supports_amend: true,
            supports_multi_leg_options: false,
            supports_cancel_on_disconnect: true,
            supports_post_only: true,
        }
    }

    fn health(&self) -> ConnectionHealth {
        self.health
    }

    fn submit_order(&mut self, order: &Order) -> Result<Option<VenueOrderId>> {
        if self.health != ConnectionHealth::Healthy {
            return Err(Error::invalid(
                "paper_venue.health",
                "gateway is not healthy",
            ));
        }
        let limit_px = match order.order_type {
            OrderType::Limit { limit_price } => Some(limit_price),
            OrderType::MidpointPeg { limit_cap } => limit_cap,
            OrderType::Market => None,
        };

        let vid = VenueOrderId(self.next_venue_id);
        self.next_venue_id = self.next_venue_id.saturating_add(1);
        self.record_journal(2, order.created_ns, &order.client_order_id.0.to_le_bytes())?;

        let mut fills = [MatchFill::default(); 32];
        let outcome = self.matcher.process_order(
            &mut self.book,
            &IncomingOrder {
                order_id: vid,
                account_id: order.account_id,
                side: order.side,
                limit_price: limit_px,
                peg: None,
                qty: order.original_qty,
                tif: order.tif,
                flags: order.flags,
                stp: order.stp,
            },
            &mut fills,
        )?;

        if let Some(reason) = outcome.reject_reason {
            self.exec_reports.push_back(LiveExecutionReport::Rejected {
                client_order_id: order.client_order_id,
                reason: format!("{reason:?}"),
                timestamp_ns: order.created_ns,
            });
            return Ok(None);
        }

        self.exec_reports.push_back(LiveExecutionReport::Accepted {
            client_order_id: order.client_order_id,
            venue_order_id: vid,
            timestamp_ns: order.created_ns,
        });

        for fill in &fills[..outcome.fill_count] {
            self.record_journal(4, order.created_ns, &fill.qty.0.to_le_bytes())?;
            // Notify maker if maker belonged to a strategy order!
            if let Some(&maker_cid) = self.venue_to_client.get(&fill.maker_order_id) {
                self.exec_reports.push_back(LiveExecutionReport::Filled {
                    client_order_id: maker_cid,
                    venue_order_id: fill.maker_order_id,
                    symbol: self.symbol,
                    side: fill.aggressor_side.opposite(),
                    fill_price: fill.price,
                    fill_qty: fill.qty,
                    role: LiquidityRole::Maker,
                    timestamp_ns: order.created_ns,
                });
                if self.book.get_order(fill.maker_order_id).is_none() {
                    self.venue_to_client.remove(&fill.maker_order_id);
                    self.client_to_venue.remove(&maker_cid);
                }
            }
            // Notify aggressor!
            self.exec_reports.push_back(LiveExecutionReport::Filled {
                client_order_id: order.client_order_id,
                venue_order_id: vid,
                symbol: self.symbol,
                side: order.side,
                fill_price: fill.price,
                fill_qty: fill.qty,
                role: LiquidityRole::Taker,
                timestamp_ns: order.created_ns,
            });
        }

        if outcome.resting_qty.0 > 0 {
            self.client_to_venue.insert(order.client_order_id, vid);
            self.venue_to_client.insert(vid, order.client_order_id);
        } else if outcome.canceled_qty.0 > 0 {
            self.exec_reports.push_back(LiveExecutionReport::Canceled {
                client_order_id: order.client_order_id,
                timestamp_ns: order.created_ns,
            });
        }

        Ok(Some(vid))
    }

    fn cancel_order(&mut self, client_order_id: ClientOrderId) -> Result<()> {
        if let Some(vid) = self.client_to_venue.remove(&client_order_id) {
            self.venue_to_client.remove(&vid);
            let _ = self.book.cancel_order(vid, LotQty(i64::MAX));
            self.exec_reports.push_back(LiveExecutionReport::Canceled {
                client_order_id,
                timestamp_ns: UnixNanos(0),
            });
        }
        Ok(())
    }

    fn poll_execution_report(&mut self) -> Result<Option<LiveExecutionReport>> {
        Ok(self.exec_reports.pop_front())
    }

    fn cancel_all_on_disconnect(&mut self) -> Result<usize> {
        let active: Vec<ClientOrderId> = self.client_to_venue.keys().copied().collect();
        let count = active.len();
        for cid in active {
            self.cancel_order(cid)?;
        }
        Ok(count)
    }
}
