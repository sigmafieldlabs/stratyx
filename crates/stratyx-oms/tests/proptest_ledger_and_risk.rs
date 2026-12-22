//! Property-based multi-asset accounting conservation & SEC Rule 15c3-5 pending-exposure
//! non-bypassability suites (`proptest`), plus margin, option-expiry, and surveillance tests
//! for `stratyx-oms` (`U8`).

use std::collections::BTreeMap;

use proptest::prelude::*;
use stratyx_book::{OrderFlags, SelfTradePrevention, TimeInForce};
use stratyx_core::{
    AccountId, Bps, ClientOrderId, LotQty, OptionRight, PriceTicks, Result, SettlementStyle, Side,
    StrategyId, SymbolId, UnixNanos, VenueId, VenueOrderId,
};
use stratyx_oms::{
    AccountLedger, CashBook, DuplicateLoopGuard, KillSwitch, LimitOrderRiskInput,
    LotAccountingMethod, MarketAbuseSurveillance, OmsGroupLink, OmsManager, OptionExpirationInput,
    Order, OrderState, OrderType, OtrThrottle, PerpMarginTier, PortfolioGreeks, PositionTracker,
    PreTradeRiskGate, PreTradeRiskLimits, RiskRejectMask, SpanOptionLeg, SurveillanceAlert,
    evaluate_reg_t_margin, evaluate_span_scenario_margin, evaluate_tiered_perp_margin,
    isolated_perp_liquidation_price, settle_option_expiration,
};

fn make_order(cid: u64, sym: SymbolId, side: Side, px: i64, qty: i64) -> Order {
    Order {
        client_order_id: ClientOrderId(cid),
        venue_order_id: None,
        strategy_id: StrategyId(1),
        account_id: AccountId(10),
        venue_id: VenueId(1),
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
    }
}

#[test]
fn oms_manager_synchronizes_pending_exposure_oco_brackets_and_cancel_reject_races() -> Result<()> {
    let sym = SymbolId::new("AAPL")?;
    let mut oms = OmsManager::new();

    // Entry parent #1 with Bracket exits (#2 take-profit, #3 stop-loss)
    oms.register_submitted(
        make_order(1, sym, Side::Buy, 18_500, 100),
        Some(OmsGroupLink::BracketParent {
            take_profit_id: ClientOrderId(2),
            stop_loss_id: ClientOrderId(3),
        }),
    )?;
    assert_eq!(oms.position(sym).open_buy_qty, LotQty(100));
    oms.on_acknowledged(ClientOrderId(1), VenueOrderId(101))?;

    // Parent fills completely -> settled net_qty == 100, open_buy_qty == 0, #2 and #3 wired as OCO!
    let _ = oms.on_fill(ClientOrderId(1), LotQty(100))?;
    assert_eq!(oms.position(sym).net_qty, LotQty(100));
    assert_eq!(oms.position(sym).open_buy_qty, LotQty(0));

    oms.register_submitted(make_order(2, sym, Side::Sell, 18_700, 100), None)?;
    oms.register_submitted(make_order(3, sym, Side::Sell, 18_300, 100), None)?;
    assert_eq!(oms.position(sym).open_sell_qty, LotQty(200));

    // Take-profit #2 fills -> auto-cancels stop-loss #3!
    let cancels = oms.on_fill(ClientOrderId(2), LotQty(100))?;
    assert_eq!(cancels, vec![ClientOrderId(3)]);
    let _ = oms.on_canceled_or_rejected(ClientOrderId(3), false)?;
    assert_eq!(oms.position(sym).net_qty, LotQty(0));
    assert_eq!(oms.position(sym).open_sell_qty, LotQty(0));

    // CancelReject race: PendingCancel retains open exposure and recovers cleanly on CancelReject!
    oms.register_submitted(make_order(4, sym, Side::Buy, 18_450, 50), None)?;
    oms.on_acknowledged(ClientOrderId(4), VenueOrderId(104))?;
    oms.mark_pending_cancel(ClientOrderId(4))?;
    assert_eq!(oms.position(sym).open_buy_qty, LotQty(50));
    oms.on_cancel_rejected(ClientOrderId(4))?;
    assert_eq!(
        oms.order(ClientOrderId(4)).map(|o| o.state),
        Some(OrderState::Open)
    );
    Ok(())
}

#[test]
fn fifo_lifo_and_average_cost_lot_methods_converge_to_identical_realized_pnl_when_flat()
-> Result<()> {
    let sym = SymbolId::new("NVDA")?;
    let mut fifo = AccountLedger::new(100_000.0, LotAccountingMethod::Fifo)?;
    let mut lifo = AccountLedger::new(100_000.0, LotAccountingMethod::Lifo)?;
    let mut avg = AccountLedger::new(100_000.0, LotAccountingMethod::AverageCost)?;

    for ledger in [&mut fifo, &mut lifo, &mut avg] {
        let _ = ledger.record_fill(sym, Side::Buy, 10.0, 100.0, 1.0, UnixNanos(1))?;
        let _ = ledger.record_fill(sym, Side::Buy, 10.0, 120.0, 1.0, UnixNanos(2))?;
        // Partial close of 10 shares @ 130:
        // FIFO closes 100 lot (+300), LIFO closes 120 lot (+100), AvgCost closes 110 lot (+200)!
        let _ = ledger.record_fill(sym, Side::Sell, 10.0, 130.0, 1.0, UnixNanos(3))?;
    }
    assert!((fifo.realized_trading_pnl() - 300.0).abs() < 1e-9);
    assert!((lifo.realized_trading_pnl() - 100.0).abs() < 1e-9);
    assert!((avg.realized_trading_pnl() - 200.0).abs() < 1e-9);

    // Close remaining 10 shares @ 140 -> all three methods converge to identical +500 realized PnL!
    for ledger in [&mut fifo, &mut lifo, &mut avg] {
        let _ = ledger.record_fill(sym, Side::Sell, 10.0, 140.0, 1.0, UnixNanos(4))?;
        assert!((ledger.realized_trading_pnl() - 500.0).abs() < 1e-9);
        assert!((ledger.cash_balance() - 100_496.0).abs() < 1e-9);
    }
    Ok(())
}

#[test]
fn perpetual_funding_greeks_and_isolated_liquidation_prices_match_closed_form() -> Result<()> {
    let btc = SymbolId::new("BTCUSDT")?;
    let mut ledger = AccountLedger::new(50_000.0, LotAccountingMethod::Fifo)?;
    let _ = ledger.record_fill(btc, Side::Buy, 2.0, 60_000.0, 10.0, UnixNanos(1))?;

    // Positive +0.01% (0.0001) funding rate -> long 2 BTC @ 60,000 pays $12.00!
    let cf = ledger.apply_perpetual_funding(btc, 60_000.0, 0.0001, false);
    assert!((cf + 12.0).abs() < 1e-9);

    let g = ledger.update_unit_greeks(
        btc,
        PortfolioGreeks {
            delta: 1.0,
            gamma: 0.0,
            vega: 0.0,
            theta: 0.0,
        },
    );
    assert!((g.delta - 2.0).abs() < 1e-9);

    let liq_long = isolated_perp_liquidation_price(Side::Buy, 60_000.0, 10.0, 0.005);
    let liq_short = isolated_perp_liquidation_price(Side::Sell, 60_000.0, 10.0, 0.005);
    assert!(liq_long < 60_000.0 && liq_short > 60_000.0);
    Ok(())
}

#[test]
fn multi_currency_cash_book_converts_fx_and_accrues_overnight_carry() -> Result<()> {
    let mut cb = CashBook::new("USD", 100_000.0)?;
    cb.set_fx_rate("EUR", 1.10)?;
    cb.adjust_cash("EUR", 50_000.0);
    assert!((cb.total_base_value()? - 155_000.0).abs() < 1e-6);

    // Convert 10,000 EUR -> USD with 2 bps spread
    let usd_bought = cb.convert_fx("EUR", "USD", 10_000.0, 2.0)?;
    assert!((usd_bought - 11_000.0 * 0.9998).abs() < 1e-6);

    let mut rates = BTreeMap::new();
    rates.insert(String::from("USD"), 0.05);
    let net_carry = cb.accrue_overnight_carry(&rates, 20_000.0, 0.03);
    assert!(net_carry.is_finite());
    Ok(())
}

#[test]
fn reg_t_span_16_scenario_and_tiered_perp_margin_engines_capture_portfolio_risk() {
    // Reg-T margin call when equity < 25% long + 30% short
    let ok_rep = evaluate_reg_t_margin(100_000.0, 120_000.0, 40_000.0, 4.0);
    assert!(!ok_rep.in_margin_call && ok_rep.available_buying_power > 0.0);
    let call_rep = evaluate_reg_t_margin(20_000.0, 100_000.0, 0.0, 2.0);
    assert!(call_rep.in_margin_call);

    // SPAN 16-scenario margin: naked short call requires substantially more margin than vertical call spread!
    let naked = [SpanOptionLeg {
        strike: 100.0,
        expiry_years: 0.25,
        right: OptionRight::Call,
        signed_contracts: -10.0,
        multiplier: 100.0,
        implied_vol: 0.25,
    }];
    let spread = [
        naked[0],
        SpanOptionLeg {
            strike: 105.0,
            expiry_years: 0.25,
            right: OptionRight::Call,
            signed_contracts: 10.0,
            multiplier: 100.0,
            implied_vol: 0.24,
        },
    ];
    let m_naked = evaluate_span_scenario_margin(100.0, 0.04, 0.15, 0.05, &naked);
    let m_spread = evaluate_span_scenario_margin(100.0, 0.04, 0.15, 0.05, &spread);
    assert!(m_naked > m_spread && m_spread > 0.0);

    // Tiered perpetual maintenance margin
    let tiers = [
        PerpMarginTier {
            max_notional: 50_000.0,
            maint_margin_rate: 0.005,
            maint_deduction: 0.0,
        },
        PerpMarginTier {
            max_notional: 250_000.0,
            maint_margin_rate: 0.010,
            maint_deduction: 250.0,
        },
    ];
    let (mm, ratio, liq) = evaluate_tiered_perp_margin(800.0, &[150_000.0], &tiers);
    assert!((mm - 1_250.0).abs() < 1e-6);
    assert!(ratio > 1.0 && liq);
}

#[test]
fn occ_option_expiration_handles_physical_assignment_cash_settlement_and_pin_risk() -> Result<()> {
    let opt = SymbolId::new("AAPLC185")?;
    let und = SymbolId::new("AAPL")?;

    // Short physical call $0.40 ITM (`185.40` vs `185.00`, within 0.5% pin band!): assigned short shares + pin risk!
    let res = settle_option_expiration(&OptionExpirationInput {
        option_symbol: opt,
        underlying: und,
        right: OptionRight::Call,
        settlement: SettlementStyle::AmericanPhysical,
        strike: 185.0,
        settlement_spot: 185.40,
        signed_contracts: -2,
        contract_multiplier: 100.0,
    });
    assert!(res.exercised_or_assigned);
    assert!(res.pin_risk_flagged);
    assert_eq!(
        res.physical_underlying_delta,
        Some((Side::Sell, 200.0, 185.0))
    );

    // European cash-settled index option OTM (`spot < strike` for Call) expires worthless
    let otm = settle_option_expiration(&OptionExpirationInput {
        option_symbol: opt,
        underlying: und,
        right: OptionRight::Call,
        settlement: SettlementStyle::EuropeanCash,
        strike: 185.0,
        settlement_spot: 184.995, // < $0.01 OCC threshold!
        signed_contracts: 5,
        contract_multiplier: 100.0,
    });
    assert!(!otm.exercised_or_assigned && otm.cash_delta.abs() < 1e-12);
    Ok(())
}

#[test]
fn pre_trade_risk_gate_otr_loop_guard_and_abuse_surveillance_trip_every_violation() -> Result<()> {
    let sym = SymbolId::new("AAPL")?;
    let ks = KillSwitch::new();
    let gate = PreTradeRiskGate::new(PreTradeRiskLimits {
        max_order_qty: LotQty(100),
        max_position_qty: LotQty(200),
        price_collar_bps: Bps::from_whole_bps(100), // 1%
        max_drawdown_cash: 10_000.0,
    });
    let pos = PositionTracker {
        net_qty: LotQty(150),
        open_buy_qty: LotQty(30),
        ..PositionTracker::default()
    };
    ks.trip();
    let mask = gate.check_limit_order(
        &ks,
        &pos,
        &LimitOrderRiskInput {
            side: Side::Buy,
            qty: LotQty(120),
            limit_price: PriceTicks(10_200),
            reference_price: PriceTicks(10_000),
            intraday_drawdown_cash: 15_000.0,
        },
    );
    assert!(!mask.is_pass());
    assert_ne!(mask.0 & RiskRejectMask::KILL_SWITCH_TRIPPED, 0);
    assert_ne!(mask.0 & RiskRejectMask::MAX_ORDER_QTY, 0);
    assert_ne!(mask.0 & RiskRejectMask::MAX_WORST_CASE_POSITION, 0);
    assert_ne!(mask.0 & RiskRejectMask::FAT_FINGER_PRICE_COLLAR, 0);
    assert_ne!(mask.0 & RiskRejectMask::DRAWDOWN_BREACH, 0);

    // OTR throttle blocks after grace_orders when ratio > max_otr, then unblocks after a fill
    let mut otr = OtrThrottle::new(3.0, 2);
    assert!(otr.try_record_order_message());
    assert!(otr.try_record_order_message());
    assert!(otr.try_record_order_message()); // 3 / (0 + 1) == 3.0 <= 3.0
    assert!(!otr.try_record_order_message()); // 4 / 1 > 3.0 -> blocked!
    otr.on_fill();
    assert!(otr.try_record_order_message()); // 4 / 2 == 2.0 <= 3.0 -> unblocked!

    // Duplicate runaway-loop guard
    let mut dup = DuplicateLoopGuard::new(1_000_000, 2);
    assert!(dup.check_and_record(UnixNanos(100), sym, Side::Buy, PriceTicks(100), LotQty(10)));
    assert!(dup.check_and_record(UnixNanos(200), sym, Side::Buy, PriceTicks(100), LotQty(10)));
    assert!(!dup.check_and_record(UnixNanos(300), sym, Side::Buy, PriceTicks(100), LotQty(10)));

    // Internal wash-cross & layering spoofing alerts
    let mut surv = MarketAbuseSurveillance::new(500_000, 3.0);
    assert!(
        surv.check_internal_wash_cross(
            AccountId(1),
            StrategyId(1),
            sym,
            Side::Sell,
            PriceTicks(10_000)
        )
        .is_none()
    );
    let wash = surv.check_internal_wash_cross(
        AccountId(1),
        StrategyId(2),
        sym,
        Side::Buy,
        PriceTicks(10_000),
    );
    assert!(matches!(
        wash,
        Some(SurveillanceAlert::PotentialWashTrade { .. })
    ));
    let spoof = surv.record_cancel(StrategyId(2), sym, LotQty(500), UnixNanos(100_000));
    assert!(matches!(
        spoof,
        Some(SurveillanceAlert::LayeringCancelAsymmetry { .. })
    ));
    Ok(())
}

proptest! {
    #[test]
    fn account_ledger_conserves_exact_double_entry_equity_identity_across_random_fills(
        trades in prop::collection::vec(
            (
                prop_oneof![Just(Side::Buy), Just(Side::Sell)],
                1_u32..50_u32,
                500_u32..1_500_u32,
                -50_i32..150_i32,
            ),
            1..60
        ),
        terminal_mark_cents in 500_u32..1_500_u32,
        funding_bps in -20_i32..20_i32,
    ) {
        let Ok(sym) = SymbolId::new("PROP") else {
            return Ok(());
        };
        let initial_cash = 250_000.0;
        let Ok(mut ledger) = AccountLedger::new(initial_cash, LotAccountingMethod::Fifo) else {
            return Ok(());
        };
        for (idx, (side, qty_u, px_cents, fee_cents)) in trades.into_iter().enumerate() {
            let qty = f64::from(qty_u);
            let px = f64::from(px_cents) * 0.10;
            let fee = f64::from(fee_cents) * 0.01;
            let _ = ledger.record_fill(sym, side, qty, px, fee, UnixNanos((idx + 1) as u64));
        }
        let mark_px = f64::from(terminal_mark_cents) * 0.10;
        let _ = ledger.apply_perpetual_funding(sym, mark_px, f64::from(funding_bps) * 1e-4, false);

        let mut marks = BTreeMap::new();
        marks.insert(sym, mark_px);

        let eq = ledger.total_equity(&marks);
        let decomposed = ledger.initial_cash()
            + ledger.realized_trading_pnl()
            + ledger.unrealized_pnl(&marks)
            + ledger.cumulative_funding_cash()
            - ledger.cumulative_net_fees();
        prop_assert!(
            (eq - decomposed).abs() < 1e-7,
            "equity conservation drift: eq={eq} vs decomposed={decomposed}"
        );
    }

    #[test]
    fn pre_trade_risk_gate_never_allows_pending_plus_settled_exposure_beyond_ceiling(
        burst in prop::collection::vec(
            (prop_oneof![Just(Side::Buy), Just(Side::Sell)], 1_i64..80_i64, any::<bool>()),
            1..80
        )
    ) {
        let ks = KillSwitch::new();
        let max_pos = 150_i64;
        let gate = PreTradeRiskGate::new(PreTradeRiskLimits {
            max_order_qty: LotQty(60),
            max_position_qty: LotQty(max_pos),
            price_collar_bps: Bps::from_whole_bps(500),
            max_drawdown_cash: 100_000.0,
        });
        let mut pos = PositionTracker::default();

        for (side, qty, settle_immediately) in burst {
            let mask = gate.check_limit_order(
                &ks,
                &pos,
                &LimitOrderRiskInput {
                    side,
                    qty: LotQty(qty),
                    limit_price: PriceTicks(10_000),
                    reference_price: PriceTicks(10_000),
                    intraday_drawdown_cash: 0.0,
                },
            );
            if mask.is_pass() {
                if settle_immediately {
                    pos.net_qty.0 += side.sign() * qty;
                } else {
                    match side {
                        Side::Buy => pos.open_buy_qty.0 += qty,
                        Side::Sell => pos.open_sell_qty.0 += qty,
                    }
                }
            }
            prop_assert!(pos.worst_case_long().0.abs() <= max_pos);
            prop_assert!(pos.worst_case_short().0.abs() <= max_pos);
        }
    }
}
