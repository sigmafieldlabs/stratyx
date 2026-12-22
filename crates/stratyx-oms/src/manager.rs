//! Deterministic `OmsManager` synchronizing order lifecycles, worst-case pending exposures, and
//! `OCO` (`One-Cancels-Other`) / `Bracket` linked order groups (`OM01`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use stratyx_core::{ClientOrderId, Error, LotQty, Result, Side, SymbolId, VenueOrderId};

use crate::order::{Order, OrderState};
use crate::position::PositionTracker;

/// Linked order relationship managed automatically by [`OmsManager`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum OmsGroupLink {
    /// One-Cancels-Other sibling order (`when A fills, cancel B`).
    OneCancelsOther {
        /// Sibling order to cancel immediately upon fill.
        peer_order_id: ClientOrderId,
    },
    /// One-Triggers-Other parent order (`when entry parent fills completely, release child`).
    OneTriggersOther {
        /// Dormant child order ID released on parent fill.
        child_order_id: ClientOrderId,
    },
    /// Bracket (`OTOCO`) parent order releasing `(take_profit_id, stop_loss_id)` as mutual `OCO`
    /// peers upon parent fill.
    BracketParent {
        /// Child take-profit order ID.
        take_profit_id: ClientOrderId,
        /// Child stop-loss order ID.
        stop_loss_id: ClientOrderId,
    },
}

/// Deterministic OMS repository keeping working orders and worst-case [`PositionTracker`]s
/// strictly synchronized across partial fills, cancellations, and `CancelReject` races.
#[derive(Debug, Clone, Default)]
pub struct OmsManager {
    orders: BTreeMap<ClientOrderId, Order>,
    positions: BTreeMap<SymbolId, PositionTracker>,
    links: BTreeMap<ClientOrderId, OmsGroupLink>,
}

impl OmsManager {
    /// Creates an empty [`OmsManager`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Looks up an [`Order`] by `client_order_id`.
    #[must_use]
    pub fn order(&self, client_order_id: ClientOrderId) -> Option<&Order> {
        self.orders.get(&client_order_id)
    }

    /// Returns the live [`PositionTracker`] for `symbol` (defaulting to flat zero).
    #[must_use]
    pub fn position(&self, symbol: SymbolId) -> PositionTracker {
        self.positions.get(&symbol).copied().unwrap_or_default()
    }

    /// Seeds or increments settled `net_qty` for `symbol` during startup exchange position reconciliation.
    pub fn seed_settled_position(&mut self, symbol: SymbolId, signed_lots: LotQty) {
        let pos = self.positions.entry(symbol).or_default();
        pos.net_qty.0 = pos.net_qty.0.saturating_add(signed_lots.0);
    }

    /// Registers a risk-approved outbound [`Order`] and immediately reserves its worst-case
    /// pending `open_buy_qty` / `open_sell_qty` exposure!
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `client_order_id` already exists or `original_qty <= 0`.
    pub fn register_submitted(
        &mut self,
        mut order: Order,
        link: Option<OmsGroupLink>,
    ) -> Result<()> {
        if order.original_qty.0 <= 0 {
            return Err(Error::invalid("oms.original_qty", "must be > 0"));
        }
        if self.orders.contains_key(&order.client_order_id) {
            return Err(Error::invalid(
                "oms.client_order_id",
                "duplicate ClientOrderId registered in OmsManager",
            ));
        }
        order.state = OrderState::PendingSubmit;
        let pos = self.positions.entry(order.symbol).or_default();
        match order.side {
            Side::Buy => {
                pos.open_buy_qty.0 = pos.open_buy_qty.0.saturating_add(order.original_qty.0)
            }
            Side::Sell => {
                pos.open_sell_qty.0 = pos.open_sell_qty.0.saturating_add(order.original_qty.0);
            }
        }
        if let Some(l) = link {
            self.links.insert(order.client_order_id, l);
        }
        self.orders.insert(order.client_order_id, order);
        Ok(())
    }

    /// Marks `client_order_id` acknowledged (`Open`) and records the exchange `venue_order_id`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::NotFound`] if unknown.
    pub fn on_acknowledged(
        &mut self,
        client_order_id: ClientOrderId,
        venue_order_id: VenueOrderId,
    ) -> Result<()> {
        let ord = self
            .orders
            .get_mut(&client_order_id)
            .ok_or_else(|| Error::NotFound {
                entity: "order",
                id: client_order_id.0.to_string(),
            })?;
        ord.venue_order_id = Some(venue_order_id);
        if ord.state == OrderState::PendingSubmit {
            ord.state = OrderState::Open;
        }
        Ok(())
    }

    /// Transitions an active order into `PendingCancel` (retaining pending exposure until confirmed!).
    ///
    /// # Errors
    ///
    /// Returns [`Error::NotFound`] or [`Error::InvalidStateTransition`] if already terminal.
    pub fn mark_pending_cancel(&mut self, client_order_id: ClientOrderId) -> Result<()> {
        let ord = self
            .orders
            .get_mut(&client_order_id)
            .ok_or_else(|| Error::NotFound {
                entity: "order",
                id: client_order_id.0.to_string(),
            })?;
        if ord.state.is_terminal() {
            return Err(Error::InvalidStateTransition {
                machine: "OrderState",
                from: ord.state.label(),
                to: OrderState::PendingCancel.label(),
            });
        }
        ord.state = OrderState::PendingCancel;
        Ok(())
    }

    /// Applies an execution fill of `fill_qty` lots, migrating `fill_qty` from pending open
    /// exposure into settled `net_qty`, and returns any linked OCO sibling IDs that must be canceled.
    ///
    /// # Errors
    ///
    /// Returns [`Error::NotFound`] or propagates [`Order::apply_fill`] errors.
    pub fn on_fill(
        &mut self,
        client_order_id: ClientOrderId,
        fill_qty: LotQty,
    ) -> Result<Vec<ClientOrderId>> {
        let (symbol, side, is_now_filled) = {
            let ord = self
                .orders
                .get_mut(&client_order_id)
                .ok_or_else(|| Error::NotFound {
                    entity: "order",
                    id: client_order_id.0.to_string(),
                })?;
            ord.apply_fill(fill_qty)?;
            (ord.symbol, ord.side, ord.state == OrderState::Filled)
        };

        let pos = self.positions.entry(symbol).or_default();
        match side {
            Side::Buy => {
                pos.open_buy_qty.0 = pos.open_buy_qty.0.saturating_sub(fill_qty.0);
                pos.net_qty.0 = pos.net_qty.0.saturating_add(fill_qty.0);
            }
            Side::Sell => {
                pos.open_sell_qty.0 = pos.open_sell_qty.0.saturating_sub(fill_qty.0);
                pos.net_qty.0 = pos.net_qty.0.saturating_sub(fill_qty.0);
            }
        }

        let mut auto_cancels = Vec::new();
        if let Some(&link) = self.links.get(&client_order_id) {
            match link {
                OmsGroupLink::OneCancelsOther { peer_order_id } => {
                    if let Some(peer) = self.orders.get(&peer_order_id)
                        && !peer.state.is_terminal()
                    {
                        auto_cancels.push(peer_order_id);
                    }
                }
                OmsGroupLink::BracketParent {
                    take_profit_id,
                    stop_loss_id,
                } if is_now_filled => {
                    // Wire the two child bracket exits together as mutual OCO peers!
                    self.links.insert(
                        take_profit_id,
                        OmsGroupLink::OneCancelsOther {
                            peer_order_id: stop_loss_id,
                        },
                    );
                    self.links.insert(
                        stop_loss_id,
                        OmsGroupLink::OneCancelsOther {
                            peer_order_id: take_profit_id,
                        },
                    );
                }
                OmsGroupLink::BracketParent { .. } | OmsGroupLink::OneTriggersOther { .. } => {}
            }
        }
        Ok(auto_cancels)
    }

    /// Processes a confirmed cancellation or venue rejection, releasing remaining open exposure.
    ///
    /// # Errors
    ///
    /// Returns [`Error::NotFound`] if `client_order_id` is unknown.
    pub fn on_canceled_or_rejected(
        &mut self,
        client_order_id: ClientOrderId,
        rejected: bool,
    ) -> Result<LotQty> {
        let ord = self
            .orders
            .get_mut(&client_order_id)
            .ok_or_else(|| Error::NotFound {
                entity: "order",
                id: client_order_id.0.to_string(),
            })?;
        let released = ord.leaves_qty();
        ord.state = if rejected {
            OrderState::Rejected
        } else {
            OrderState::Canceled
        };
        let pos = self.positions.entry(ord.symbol).or_default();
        match ord.side {
            Side::Buy => pos.open_buy_qty.0 = pos.open_buy_qty.0.saturating_sub(released.0),
            Side::Sell => pos.open_sell_qty.0 = pos.open_sell_qty.0.saturating_sub(released.0),
        }
        Ok(released)
    }

    /// Processes an exchange `CancelReject` race without erroneously releasing remaining open exposure.
    ///
    /// # Errors
    ///
    /// Returns [`Error::NotFound`] or propagates [`Order::on_cancel_rejected`].
    pub fn on_cancel_rejected(&mut self, client_order_id: ClientOrderId) -> Result<()> {
        let ord = self
            .orders
            .get_mut(&client_order_id)
            .ok_or_else(|| Error::NotFound {
                entity: "order",
                id: client_order_id.0.to_string(),
            })?;
        ord.on_cancel_rejected()
    }
}
