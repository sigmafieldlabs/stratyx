//! Multiplexed multi-venue [`ExchangeRouter`] routing outbound orders and cancellations across $M$
//! heterogeneous [`ExecutionGateway`]s simultaneously (`U6`).

use std::collections::BTreeMap;

use stratyx_core::{ClientOrderId, Error, Result, VenueId, VenueOrderId};
use stratyx_oms::Order;

use crate::gateway::{ConnectionHealth, ExecutionGateway, LiveExecutionReport, VenueCapabilities};

/// Multiplexed multi-venue [`ExecutionGateway`] routing orders by `order.venue_id` and polling
/// execution reports fairly across all registered venues (`U6`).
pub struct ExchangeRouter {
    gateways: BTreeMap<VenueId, Box<dyn ExecutionGateway>>,
    order_venue_map: BTreeMap<ClientOrderId, VenueId>,
    poll_cursor: usize,
}

impl core::fmt::Debug for ExchangeRouter {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("ExchangeRouter")
            .field(
                "registered_venues",
                &self.gateways.keys().collect::<Vec<_>>(),
            )
            .field("tracked_orders", &self.order_venue_map.len())
            .finish()
    }
}

impl Default for ExchangeRouter {
    fn default() -> Self {
        Self::new()
    }
}

impl ExchangeRouter {
    /// Creates an empty [`ExchangeRouter`].
    #[must_use]
    pub fn new() -> Self {
        Self {
            gateways: BTreeMap::new(),
            order_venue_map: BTreeMap::new(),
            poll_cursor: 0,
        }
    }

    /// Registers an [`ExecutionGateway`] for `venue_id`.
    pub fn register_gateway(&mut self, venue_id: VenueId, gateway: Box<dyn ExecutionGateway>) {
        self.gateways.insert(venue_id, gateway);
    }

    /// Number of registered execution venues.
    #[must_use]
    pub fn venue_count(&self) -> usize {
        self.gateways.len()
    }
}

impl ExecutionGateway for ExchangeRouter {
    fn capabilities(&self) -> VenueCapabilities {
        VenueCapabilities {
            venue_id: VenueId(0),
            supports_amend: self
                .gateways
                .values()
                .all(|g| g.capabilities().supports_amend),
            supports_multi_leg_options: self
                .gateways
                .values()
                .any(|g| g.capabilities().supports_multi_leg_options),
            supports_cancel_on_disconnect: self
                .gateways
                .values()
                .all(|g| g.capabilities().supports_cancel_on_disconnect),
            supports_post_only: self
                .gateways
                .values()
                .all(|g| g.capabilities().supports_post_only),
        }
    }

    fn health(&self) -> ConnectionHealth {
        if self.gateways.is_empty() {
            return ConnectionHealth::Disconnected;
        }
        if self
            .gateways
            .values()
            .all(|g| g.health() == ConnectionHealth::Healthy)
        {
            ConnectionHealth::Healthy
        } else if self
            .gateways
            .values()
            .any(|g| g.health() == ConnectionHealth::Healthy)
        {
            ConnectionHealth::Degraded
        } else {
            ConnectionHealth::Disconnected
        }
    }

    fn submit_order(&mut self, order: &Order) -> Result<Option<VenueOrderId>> {
        let Some(gw) = self.gateways.get_mut(&order.venue_id) else {
            return Err(Error::NotFound {
                entity: "venue",
                id: order.venue_id.0.to_string(),
            });
        };
        let vid = gw.submit_order(order)?;
        self.order_venue_map
            .insert(order.client_order_id, order.venue_id);
        Ok(vid)
    }

    fn cancel_order(&mut self, client_order_id: ClientOrderId) -> Result<()> {
        let Some(&venue_id) = self.order_venue_map.get(&client_order_id) else {
            return Err(Error::NotFound {
                entity: "order",
                id: client_order_id.0.to_string(),
            });
        };
        let Some(gw) = self.gateways.get_mut(&venue_id) else {
            return Err(Error::NotFound {
                entity: "venue",
                id: venue_id.0.to_string(),
            });
        };
        gw.cancel_order(client_order_id)
    }

    fn poll_execution_report(&mut self) -> Result<Option<LiveExecutionReport>> {
        let venue_ids: Vec<VenueId> = self.gateways.keys().copied().collect();
        if venue_ids.is_empty() {
            return Ok(None);
        }
        let n = venue_ids.len();
        for offset in 0..n {
            let idx = (self.poll_cursor + offset) % n;
            let vid = venue_ids[idx];
            if let Some(gw) = self.gateways.get_mut(&vid)
                && let Some(rep) = gw.poll_execution_report()?
            {
                self.poll_cursor = (idx + 1) % n;
                return Ok(Some(rep));
            }
        }
        Ok(None)
    }

    fn cancel_all_on_disconnect(&mut self) -> Result<usize> {
        let mut total = 0_usize;
        for gw in self.gateways.values_mut() {
            total = total.saturating_add(gw.cancel_all_on_disconnect()?);
        }
        Ok(total)
    }
}
