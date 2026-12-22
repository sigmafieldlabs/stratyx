//! Pre- and post-trade market-abuse self-surveillance (`Wash-Trade` & `Layering / Spoofing`
//! monitors, MiFID II MAR / SEC 10b-5 compliance, `OM03`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use stratyx_core::{AccountId, LotQty, PriceTicks, Side, StrategyId, SymbolId, UnixNanos};

/// Compliance surveillance alert emitted when self-cross or spoofing heuristics trigger.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum SurveillanceAlert {
    /// Two strategies under the same beneficial [`AccountId`] attempted to cross at or through price.
    PotentialWashTrade {
        /// Shared beneficial account.
        account_id: AccountId,
        /// Resting passive strategy.
        resting_strategy: StrategyId,
        /// Incoming aggressive strategy.
        incoming_strategy: StrategyId,
        /// Instrument symbol.
        symbol: SymbolId,
        /// Crossed price level.
        crossed_price: PriceTicks,
    },
    /// High-volume rapid cancellations skewed heavily to one book side (`Layering / Spoofing`).
    LayeringCancelAsymmetry {
        /// Strategy under review.
        strategy_id: StrategyId,
        /// Instrument symbol.
        symbol: SymbolId,
        /// Observed fast-cancel-to-fill volume ratio (`>> 1.0`).
        fast_cancel_to_fill_ratio: f64,
    },
}

#[derive(Debug, Clone, Copy)]
struct WorkingInternalQuote {
    strategy_id: StrategyId,
    best_bid: Option<PriceTicks>,
    best_ask: Option<PriceTicks>,
}

/// Firm-wide internal wash-trade blocker and fast-cancel spoofing ratio monitor.
#[derive(Debug, Clone)]
pub struct MarketAbuseSurveillance {
    fast_cancel_threshold_ns: u64,
    spoof_ratio_threshold: f64,
    quotes_by_acct_sym: BTreeMap<(AccountId, SymbolId), Vec<WorkingInternalQuote>>,
    fast_canceled_lots: BTreeMap<(StrategyId, SymbolId), i64>,
    executed_lots: BTreeMap<(StrategyId, SymbolId), i64>,
}

impl MarketAbuseSurveillance {
    /// Constructs a [`MarketAbuseSurveillance`] monitor.
    #[must_use]
    pub fn new(fast_cancel_threshold_ns: u64, spoof_ratio_threshold: f64) -> Self {
        Self {
            fast_cancel_threshold_ns,
            spoof_ratio_threshold: spoof_ratio_threshold.max(2.0),
            quotes_by_acct_sym: BTreeMap::new(),
            fast_canceled_lots: BTreeMap::new(),
            executed_lots: BTreeMap::new(),
        }
    }

    /// Registers or updates `strategy_id`'s resting BBO under beneficial `account_id`, checking
    /// whether a sibling strategy under the *same* `account_id` would wash-cross!
    pub fn check_internal_wash_cross(
        &mut self,
        account_id: AccountId,
        strategy_id: StrategyId,
        symbol: SymbolId,
        side: Side,
        limit_price: PriceTicks,
    ) -> Option<SurveillanceAlert> {
        let entries = self
            .quotes_by_acct_sym
            .entry((account_id, symbol))
            .or_default();

        for peer in entries.iter() {
            if peer.strategy_id == strategy_id {
                continue;
            }
            let crosses = match side {
                Side::Buy => peer.best_ask.is_some_and(|ask| limit_price >= ask),
                Side::Sell => peer.best_bid.is_some_and(|bid| limit_price <= bid),
            };
            if crosses {
                return Some(SurveillanceAlert::PotentialWashTrade {
                    account_id,
                    resting_strategy: peer.strategy_id,
                    incoming_strategy: strategy_id,
                    symbol,
                    crossed_price: limit_price,
                });
            }
        }

        if let Some(existing) = entries.iter_mut().find(|e| e.strategy_id == strategy_id) {
            match side {
                Side::Buy => existing.best_bid = Some(limit_price),
                Side::Sell => existing.best_ask = Some(limit_price),
            }
        } else {
            entries.push(WorkingInternalQuote {
                strategy_id,
                best_bid: if side == Side::Buy {
                    Some(limit_price)
                } else {
                    None
                },
                best_ask: if side == Side::Sell {
                    Some(limit_price)
                } else {
                    None
                },
            });
        }
        None
    }

    /// Records an executed fill quantity for spoofing ratio baseline tracking.
    pub fn record_fill(&mut self, strategy_id: StrategyId, symbol: SymbolId, qty: LotQty) {
        let entry = self.executed_lots.entry((strategy_id, symbol)).or_default();
        *entry = entry.saturating_add(qty.0.max(0));
    }

    /// Records a cancellation of an order that rested for `order_lifetime_ns`, emitting a
    /// [`SurveillanceAlert::LayeringCancelAsymmetry`] alert if short-lived cancels dominate fills.
    pub fn record_cancel(
        &mut self,
        strategy_id: StrategyId,
        symbol: SymbolId,
        canceled_qty: LotQty,
        order_lifetime_ns: UnixNanos,
    ) -> Option<SurveillanceAlert> {
        if order_lifetime_ns.0 > self.fast_cancel_threshold_ns || canceled_qty.0 <= 0 {
            return None;
        }
        let fast = self
            .fast_canceled_lots
            .entry((strategy_id, symbol))
            .or_default();
        *fast = fast.saturating_add(canceled_qty.0);
        let filled = self
            .executed_lots
            .get(&(strategy_id, symbol))
            .copied()
            .unwrap_or(0);
        let ratio = (*fast as f64) / (filled.max(100) as f64);
        if ratio >= self.spoof_ratio_threshold {
            Some(SurveillanceAlert::LayeringCancelAsymmetry {
                strategy_id,
                symbol,
                fast_cancel_to_fill_ratio: ratio,
            })
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use stratyx_book::{OrderFlags, SelfTradePrevention, TimeInForce};
    use stratyx_core::{
        AccountId, Bps, ClientOrderId, LotQty, PriceTicks, Result, Side, StrategyId, SymbolId,
        UnixNanos, VenueId,
    };

    use crate::{
        AccountLedger, DuplicateLoopGuard, KillSwitch, LimitOrderRiskInput, LotAccountingMethod,
        MarketAbuseSurveillance, OmsGroupLink, OmsManager, Order, OrderState, OrderType,
        OtrThrottle, PortfolioGreeks, PositionTracker, PreTradeRiskGate, PreTradeRiskLimits,
        RiskRejectMask, isolated_perp_liquidation_price,
    };

    #[test]
    fn oms_manager_oco_and_account_ledger_conservation_hold_identically() -> Result<()> {
        let sym = SymbolId::new("BTCUSDT")?;
        let mut oms = OmsManager::new();
        let make_ord = |cid: u64, side: Side, px: i64, qty: i64| Order {
            client_order_id: ClientOrderId(cid),
            venue_order_id: None,
            strategy_id: StrategyId(1),
            account_id: AccountId(1),
            venue_id: VenueId(201),
            symbol: sym,
            side,
            order_type: OrderType::Limit {
                limit_price: PriceTicks(px),
            },
            tif: TimeInForce::Gtc,
            flags: OrderFlags::default(),
            stp: SelfTradePrevention::CancelNewest,
            original_qty: LotQty(qty),
            filled_qty: LotQty::ZERO,
            state: OrderState::New,
            created_ns: UnixNanos(1_000),
        };

        oms.register_submitted(make_ord(1, Side::Sell, 105_000, 10), None)?;
        oms.register_submitted(
            make_ord(2, Side::Sell, 95_000, 10),
            Some(OmsGroupLink::OneCancelsOther {
                peer_order_id: ClientOrderId(1),
            }),
        )?;
        assert_eq!(oms.position(sym).open_sell_qty, LotQty(20));

        // Filling OCO order #2 emits auto-cancel for order #1!
        let to_cancel = oms.on_fill(ClientOrderId(2), LotQty(10))?;
        assert_eq!(to_cancel, vec![ClientOrderId(1)]);
        let _ = oms.on_canceled_or_rejected(ClientOrderId(1), false)?;
        assert_eq!(oms.position(sym).open_sell_qty, LotQty::ZERO);
        assert_eq!(oms.position(sym).net_qty, LotQty(-10));

        // Multi-asset AccountLedger conservation check across FIFO buys, partial close, fees, and perp funding
        let mut ledger = AccountLedger::new(100_000.0, LotAccountingMethod::Fifo)?;
        let _ = ledger.record_fill(sym, Side::Buy, 2.0, 50_000.0, 10.0, UnixNanos(1))?;
        let _ = ledger.record_fill(sym, Side::Buy, 1.0, 52_000.0, 5.0, UnixNanos(2))?;
        let realized = ledger.record_fill(sym, Side::Sell, 2.5, 54_000.0, 12.0, UnixNanos(3))?;
        // FIFO closes 2.0 @ 50k (+8,000) and 0.5 @ 52k (+1,000) => +9,000 gross realized!
        assert!((realized - 9_000.0).abs() < 1e-9);

        // Apply +1 bp funding rate on remaining 0.5 BTC long @ 55,000 mark (-2.75 USD paid)
        let funding = ledger.apply_perpetual_funding(sym, 55_000.0, 0.0001, false);
        assert!((funding + 2.75).abs() < 1e-9);

        let mut marks = BTreeMap::new();
        marks.insert(sym, 55_000.0);
        let unrl = ledger.unrealized_pnl(&marks);
        // Remaining 0.5 lot from 52,000 marked at 55,000 => +1,500 unrealized
        assert!((unrl - 1_500.0).abs() < 1e-9);

        let expected_eq =
            100_000.0 + ledger.realized_trading_pnl() + unrl + ledger.cumulative_funding_cash()
                - ledger.cumulative_net_fees();
        assert!((ledger.total_equity(&marks) - expected_eq).abs() < 1e-9);

        let _ = ledger.update_unit_greeks(
            sym,
            PortfolioGreeks {
                delta: 1.0,
                gamma: 0.0,
                vega: 0.0,
                theta: 0.0,
            },
        );
        assert!((ledger.total_portfolio_greeks().delta - 0.5).abs() < 1e-9);
        assert!(isolated_perp_liquidation_price(Side::Buy, 50_000.0, 10.0, 0.005) < 50_000.0);
        Ok(())
    }

    #[test]
    fn risk_gate_otr_loop_breaker_and_surveillance_catch_violations() -> Result<()> {
        let sym = SymbolId::new("AAPL")?;
        let gate = PreTradeRiskGate::new(PreTradeRiskLimits {
            max_order_qty: LotQty(500),
            max_position_qty: LotQty(1_000),
            price_collar_bps: Bps::from_whole_bps(100),
            max_drawdown_cash: 50_000.0,
        });
        let ks = KillSwitch::new();
        let pos = PositionTracker {
            net_qty: LotQty(400),
            open_buy_qty: LotQty(500),
            ..PositionTracker::default()
        };
        let bad = gate.check_limit_order(
            &ks,
            &pos,
            &LimitOrderRiskInput {
                side: Side::Buy,
                qty: LotQty(200),
                limit_price: PriceTicks(10_200),
                reference_price: PriceTicks(10_000),
                intraday_drawdown_cash: 1_000.0,
            },
        );
        assert_ne!(bad.0 & RiskRejectMask::MAX_WORST_CASE_POSITION, 0);
        assert_ne!(bad.0 & RiskRejectMask::FAT_FINGER_PRICE_COLLAR, 0);

        let mut otr = OtrThrottle::new(5.0, 3);
        for _ in 0..5 {
            assert!(otr.try_record_order_message());
        }
        assert!(!otr.try_record_order_message());
        otr.on_fill();
        assert!(otr.try_record_order_message());

        let mut loop_guard = DuplicateLoopGuard::new(1_000_000, 2);
        assert!(loop_guard.check_and_record(
            UnixNanos(100),
            sym,
            Side::Buy,
            PriceTicks(100),
            LotQty(10),
        ));
        assert!(loop_guard.check_and_record(
            UnixNanos(200),
            sym,
            Side::Buy,
            PriceTicks(100),
            LotQty(10),
        ));
        assert!(!loop_guard.check_and_record(
            UnixNanos(300),
            sym,
            Side::Buy,
            PriceTicks(100),
            LotQty(10),
        ));

        let mut surv = MarketAbuseSurveillance::new(50_000_000, 5.0);
        assert!(
            surv.check_internal_wash_cross(
                AccountId(9),
                StrategyId(1),
                sym,
                Side::Sell,
                PriceTicks(18_500),
            )
            .is_none()
        );
        // Sibling StrategyId(2) on same AccountId(9) crossing 18_500 triggers wash-trade alert!
        assert!(
            surv.check_internal_wash_cross(
                AccountId(9),
                StrategyId(2),
                sym,
                Side::Buy,
                PriceTicks(18_500),
            )
            .is_some()
        );
        assert!(
            surv.record_cancel(StrategyId(1), sym, LotQty(600), UnixNanos(5_000_000))
                .is_some()
        );
        Ok(())
    }
}
