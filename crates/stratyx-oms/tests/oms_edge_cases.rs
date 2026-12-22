//! Granular single-responsibility boundary and error-path tests for `stratyx-oms` (`U8`).

use stratyx_book::{OrderFlags, SelfTradePrevention, TimeInForce};
use stratyx_core::{
    AccountId, ClientOrderId, LotQty, OptionRight, PriceTicks, Result, SettlementStyle, Side,
    StrategyId, SymbolId, UnixNanos, VenueId, VenueOrderId,
};
use stratyx_oms::{
    AccountLedger, CashBook, KillSwitch, LotAccountingMethod, OmsGroupLink, OmsManager,
    OptionExpirationInput, Order, OrderState, OrderType, PortfolioGreeks, PositionTracker,
    evaluate_reg_t_margin, evaluate_span_scenario_margin, evaluate_tiered_perp_margin,
    isolated_perp_liquidation_price, settle_option_expiration,
};

fn ord(cid: u64, sym: SymbolId, side: Side, qty: i64) -> Order {
    Order {
        client_order_id: ClientOrderId(cid),
        venue_order_id: None,
        strategy_id: StrategyId(1),
        account_id: AccountId(1),
        venue_id: VenueId(1),
        symbol: sym,
        side,
        order_type: OrderType::Limit {
            limit_price: PriceTicks(10_000),
        },
        tif: TimeInForce::Gtc,
        flags: OrderFlags::default(),
        stp: SelfTradePrevention::CancelNewest,
        original_qty: LotQty(qty),
        filled_qty: LotQty::ZERO,
        state: OrderState::New,
        created_ns: UnixNanos(1),
    }
}

#[test]
fn order_apply_fill_rejects_zero_and_overfill_quantities() -> Result<()> {
    let sym = SymbolId::new("AAPL")?;
    let mut o = ord(1, sym, Side::Buy, 10);
    o.state = OrderState::Open;
    assert!(o.apply_fill(LotQty(0)).is_err());
    assert!(o.apply_fill(LotQty(11)).is_err());
    Ok(())
}

#[test]
fn order_partial_fill_transitions_to_partially_filled_then_filled() -> Result<()> {
    let sym = SymbolId::new("AAPL")?;
    let mut o = ord(1, sym, Side::Buy, 10);
    o.state = OrderState::Open;
    o.apply_fill(LotQty(4))?;
    assert_eq!(o.state, OrderState::PartiallyFilled);
    assert_eq!(o.leaves_qty(), LotQty(6));
    o.apply_fill(LotQty(6))?;
    assert_eq!(o.state, OrderState::Filled);
    assert!(o.state.is_terminal());
    Ok(())
}

#[test]
fn oms_manager_rejects_zero_qty_and_duplicate_client_order_id() -> Result<()> {
    let sym = SymbolId::new("AAPL")?;
    let mut oms = OmsManager::new();
    assert!(
        oms.register_submitted(ord(1, sym, Side::Buy, 0), None)
            .is_err()
    );
    oms.register_submitted(ord(1, sym, Side::Buy, 10), None)?;
    assert!(
        oms.register_submitted(ord(1, sym, Side::Buy, 10), None)
            .is_err()
    );
    Ok(())
}

#[test]
fn oms_manager_rejects_unknown_order_on_ack_fill_and_cancel() {
    let mut oms = OmsManager::new();
    assert!(
        oms.on_acknowledged(ClientOrderId(99), VenueOrderId(1))
            .is_err()
    );
    assert!(oms.on_fill(ClientOrderId(99), LotQty(5)).is_err());
    assert!(oms.mark_pending_cancel(ClientOrderId(99)).is_err());
    assert!(
        oms.on_canceled_or_rejected(ClientOrderId(99), false)
            .is_err()
    );
    assert!(oms.on_cancel_rejected(ClientOrderId(99)).is_err());
}

#[test]
fn oms_manager_rejects_pending_cancel_on_terminal_filled_order() -> Result<()> {
    let sym = SymbolId::new("AAPL")?;
    let mut oms = OmsManager::new();
    oms.register_submitted(ord(1, sym, Side::Buy, 10), None)?;
    let _ = oms.on_fill(ClientOrderId(1), LotQty(10))?;
    assert!(oms.mark_pending_cancel(ClientOrderId(1)).is_err());
    Ok(())
}

#[test]
fn oms_manager_venue_rejection_releases_reserved_sell_exposure() -> Result<()> {
    let sym = SymbolId::new("AAPL")?;
    let mut oms = OmsManager::new();
    oms.register_submitted(ord(1, sym, Side::Sell, 25), None)?;
    assert_eq!(oms.position(sym).open_sell_qty, LotQty(25));
    let rel = oms.on_canceled_or_rejected(ClientOrderId(1), true)?;
    assert_eq!(rel, LotQty(25));
    assert_eq!(oms.position(sym).open_sell_qty, LotQty(0));
    assert_eq!(
        oms.order(ClientOrderId(1)).map(|o| o.state),
        Some(OrderState::Rejected)
    );
    Ok(())
}

#[test]
fn oms_manager_accepts_one_triggers_other_group_link() -> Result<()> {
    let sym = SymbolId::new("AAPL")?;
    let mut oms = OmsManager::new();
    oms.register_submitted(
        ord(1, sym, Side::Buy, 10),
        Some(OmsGroupLink::OneTriggersOther {
            child_order_id: ClientOrderId(2),
        }),
    )?;
    assert!(oms.on_fill(ClientOrderId(1), LotQty(10))?.is_empty());
    Ok(())
}

#[test]
fn account_ledger_rejects_non_finite_initial_cash_and_invalid_fills() -> Result<()> {
    assert!(AccountLedger::new(f64::NAN, LotAccountingMethod::Fifo).is_err());
    let sym = SymbolId::new("AAPL")?;
    let mut l = AccountLedger::new(10_000.0, LotAccountingMethod::Fifo)?;
    assert!(
        l.record_fill(sym, Side::Buy, 0.0, 100.0, 0.0, UnixNanos(1))
            .is_err()
    );
    assert!(
        l.record_fill(sym, Side::Buy, 10.0, -5.0, 0.0, UnixNanos(1))
            .is_err()
    );
    Ok(())
}

#[test]
fn account_ledger_scales_futures_pnl_by_contract_multiplier() -> Result<()> {
    let es = SymbolId::new("ESZ6")?;
    let mut l = AccountLedger::new(100_000.0, LotAccountingMethod::Fifo)?;
    l.set_contract_multiplier(es, 50.0);
    let _ = l.record_fill(es, Side::Buy, 2.0, 5_000.0, 4.0, UnixNanos(1))?;
    let step_pnl = l.record_fill(es, Side::Sell, 2.0, 5_010.0, 4.0, UnixNanos(2))?;
    // 2 contracts * +10 pts * $50/pt == +$1,000.00!
    assert!((step_pnl - 1_000.0).abs() < 1e-9);
    Ok(())
}

#[test]
fn account_ledger_handles_position_flip_from_long_directly_to_short() -> Result<()> {
    let sym = SymbolId::new("NVDA")?;
    let mut l = AccountLedger::new(50_000.0, LotAccountingMethod::Fifo)?;
    let _ = l.record_fill(sym, Side::Buy, 10.0, 100.0, 0.0, UnixNanos(1))?;
    let pnl = l.record_fill(sym, Side::Sell, 25.0, 110.0, 0.0, UnixNanos(2))?;
    assert!((pnl - 100.0).abs() < 1e-9);
    assert!((l.net_position(sym) + 15.0).abs() < 1e-9);
    Ok(())
}

#[test]
fn account_ledger_inverse_perpetual_funding_credits_shorts_when_rate_positive() -> Result<()> {
    let btc = SymbolId::new("XBTUSD")?;
    let mut l = AccountLedger::new(1.0, LotAccountingMethod::Fifo)?;
    let _ = l.record_fill(btc, Side::Sell, 50_000.0, 50_000.0, 0.0, UnixNanos(1))?;
    let cf = l.apply_perpetual_funding(btc, 50_000.0, 0.001, true);
    assert!((cf - 0.001).abs() < 1e-12);
    Ok(())
}

#[test]
fn cash_book_rejects_empty_currency_bad_fx_rate_and_missing_fx_conversion() -> Result<()> {
    assert!(CashBook::new("", 100.0).is_err());
    assert!(CashBook::new("USD", f64::INFINITY).is_err());
    let mut cb = CashBook::new("USD", 1_000.0)?;
    assert!(cb.set_fx_rate("EUR", 0.0).is_err());
    assert!(cb.convert_fx("USD", "JPY", 100.0, 0.0).is_err());
    cb.adjust_cash("GBP", 500.0);
    assert!(cb.total_base_value().is_err()); // GBP has non-zero balance without FX rate!
    Ok(())
}

#[test]
fn kill_switch_reset_clears_tripped_flag() {
    let ks = KillSwitch::new();
    assert!(!ks.is_tripped());
    ks.trip();
    assert!(ks.is_tripped());
    ks.reset();
    assert!(!ks.is_tripped());
}

#[test]
fn portfolio_greeks_add_scaled_accumulates_all_four_sensitivities() {
    let g1 = PortfolioGreeks {
        delta: 0.5,
        gamma: 0.02,
        vega: 0.15,
        theta: -0.04,
    };
    let tot = PortfolioGreeks::default().add_scaled(g1, 10.0);
    assert!((tot.delta - 5.0).abs() < 1e-12 && (tot.theta + 0.4).abs() < 1e-12);
}

#[test]
fn position_tracker_worst_case_bounds_account_for_signed_inventory() {
    let p = PositionTracker {
        net_qty: LotQty(-40),
        open_buy_qty: LotQty(100),
        open_sell_qty: LotQty(30),
        ..PositionTracker::default()
    };
    assert_eq!(p.worst_case_long(), LotQty(60));
    assert_eq!(p.worst_case_short(), LotQty(-70));
}

#[test]
fn span_margin_returns_zero_on_empty_portfolio_and_tiered_perp_handles_flat() {
    assert_eq!(
        evaluate_span_scenario_margin(100.0, 0.04, 0.15, 0.05, &[]),
        0.0
    );
    assert_eq!(
        evaluate_tiered_perp_margin(10_000.0, &[], &[]),
        (0.0, 0.0, false)
    );
    assert_eq!(
        isolated_perp_liquidation_price(Side::Buy, 0.0, 5.0, 0.01),
        0.0
    );
    let rep = evaluate_reg_t_margin(50_000.0, 0.0, 0.0, 4.0);
    assert!((rep.available_buying_power - 200_000.0).abs() < 1e-9);
}

#[test]
fn occ_option_expiration_handles_long_put_physical_delivery_and_cash_call() -> Result<()> {
    let opt = SymbolId::new("PUT100")?;
    let und = SymbolId::new("SPY")?;
    let long_put = settle_option_expiration(&OptionExpirationInput {
        option_symbol: opt,
        underlying: und,
        right: OptionRight::Put,
        settlement: SettlementStyle::AmericanPhysical,
        strike: 100.0,
        settlement_spot: 92.0,
        signed_contracts: 3,
        contract_multiplier: 100.0,
    });
    assert!(long_put.exercised_or_assigned);
    assert_eq!(
        long_put.physical_underlying_delta,
        Some((Side::Sell, 300.0, 100.0))
    );

    let cash_call = settle_option_expiration(&OptionExpirationInput {
        option_symbol: opt,
        underlying: und,
        right: OptionRight::Call,
        settlement: SettlementStyle::EuropeanCash,
        strike: 5_000.0,
        settlement_spot: 5_025.0,
        signed_contracts: 2,
        contract_multiplier: 100.0,
    });
    assert!((cash_call.cash_delta - 5_000.0).abs() < 1e-9);
    Ok(())
}
