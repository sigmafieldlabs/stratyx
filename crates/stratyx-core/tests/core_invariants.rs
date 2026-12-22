//! Comprehensive unit, boundary, adversarial, and property-based conservation tests for
//! `stratyx-core` (`U8`).

use proptest::prelude::*;
use rust_decimal::Decimal;
use stratyx_core::{
    AssetClass, Bps, CivilDate, Clock, Error, ExchangeCalendar, FeeSchedule, LiquidityRole, LotQty,
    LuldPriceBands, ManualClock, PriceTicks, RegShoSsrState, Result, SessionPhase, Side, SimClock,
    SymbolId, TickLadder, TickRule, TickScale, UnixNanos, ValidationReport, good_friday,
    is_nyse_early_close, is_nyse_holiday, third_friday_of_month, us_eastern_utc_offset_secs,
};

#[test]
fn symbol_id_packs_up_to_eight_bytes_and_preserves_lexicographic_order() -> Result<()> {
    let a = SymbolId::new("AAPL")?;
    let b = SymbolId::new("AAPL1")?;
    let c = SymbolId::new("BTCUSDT8")?;
    assert!(a < b && b < c);
    assert_eq!(a.to_string(), "AAPL");
    assert_eq!(c.to_string(), "BTCUSDT8");
    Ok(())
}

#[test]
fn symbol_id_rejects_empty_overlong_whitespace_and_control_bytes() {
    assert!(SymbolId::new("").is_err());
    assert!(SymbolId::new("TOO_LONG9").is_err());
    assert!(SymbolId::new("AA PL").is_err());
    assert!(SymbolId::new("AAPL\n").is_err());
    assert!(SymbolId::new("AAPL\x00").is_err());
}

#[test]
fn symbol_id_serde_roundtrips_human_string_and_accepts_legacy_u64() -> Result<()> {
    let sym = SymbolId::new("NVDA")?;
    let json = serde_json::to_string(&sym).map_err(|e| Error::invalid("serde", e.to_string()))?;
    assert_eq!(json, "\"NVDA\"");
    let decoded: SymbolId =
        serde_json::from_str(&json).map_err(|e| Error::invalid("serde", e.to_string()))?;
    assert_eq!(decoded, sym);

    let legacy: SymbolId = serde_json::from_str(&sym.as_u64().to_string())
        .map_err(|e| Error::invalid("serde_u64", e.to_string()))?;
    assert_eq!(legacy, sym);
    Ok(())
}

#[test]
fn price_ticks_and_lot_qty_detect_64bit_overflow_and_underflow() -> Result<()> {
    assert_eq!(
        PriceTicks(100).checked_add(PriceTicks(25))?,
        PriceTicks(125)
    );
    assert!(PriceTicks(i64::MAX).checked_add(PriceTicks(1)).is_err());
    assert!(PriceTicks(i64::MIN).checked_sub(PriceTicks(1)).is_err());

    assert_eq!(LotQty(50).checked_sub(LotQty(20))?, LotQty(30));
    assert!(LotQty(i64::MAX).checked_add(LotQty(1)).is_err());
    assert!(LotQty(i64::MIN).checked_sub(LotQty(1)).is_err());
    Ok(())
}

#[test]
fn bps_fraction_handles_positive_fees_and_negative_maker_rebates() {
    let taker = Bps::from_whole_bps(3);
    let maker_rebate = Bps(-15); // -1.5 bps
    assert!((taker.as_fraction() - 0.0003).abs() < 1e-12);
    assert!((maker_rebate.as_fraction() + 0.00015).abs() < 1e-12);
}

#[test]
fn tick_scale_rejects_non_positive_components_and_excess_decimals() {
    assert!(TickScale::new(Decimal::ZERO, Decimal::ONE, Decimal::ONE).is_err());
    assert!(TickScale::new(Decimal::new(-1, 2), Decimal::ONE, Decimal::ONE).is_err());
    assert!(TickScale::new(Decimal::new(1, 2), Decimal::ZERO, Decimal::ONE).is_err());
    assert!(TickScale::new(Decimal::new(1, 2), Decimal::ONE, Decimal::ZERO).is_err());
    assert!(TickScale::standard_decimals(13).is_err());
}

#[test]
fn tick_scale_computes_exact_futures_notional_and_quantizes_f64() -> Result<()> {
    // CME E-mini S&P 500: $0.25 tick, 1 contract lot, $50 multiplier
    let es = TickScale::new(Decimal::new(25, 2), Decimal::ONE, Decimal::from(50))?;
    let ticks = es.price_f64_to_ticks_nearest(5_000.25)?;
    assert_eq!(ticks, PriceTicks(20_001));
    assert_eq!(
        es.notional_decimal(ticks, LotQty(2)),
        Decimal::new(50_002_500, 2)
    );
    assert!(es.price_f64_to_ticks_nearest(-1.0).is_err());
    assert!(es.price_f64_to_ticks_nearest(f64::NAN).is_err());
    Ok(())
}

#[test]
fn piecewise_tick_ladder_enforces_multi_band_price_grids() -> Result<()> {
    assert!(TickLadder::new(vec![]).is_err());
    assert!(
        TickLadder::new(vec![
            TickRule {
                lower_bound_ticks: PriceTicks(100),
                step_ticks: 1
            },
            TickRule {
                lower_bound_ticks: PriceTicks(100),
                step_ticks: 5
            },
        ])
        .is_err()
    );

    let ladder = TickLadder::new(vec![
        TickRule {
            lower_bound_ticks: PriceTicks(0),
            step_ticks: 1,
        },
        TickRule {
            lower_bound_ticks: PriceTicks(1_000),
            step_ticks: 5,
        },
        TickRule {
            lower_bound_ticks: PriceTicks(10_000),
            step_ticks: 25,
        },
    ])?;
    assert!(ladder.is_valid_tick(PriceTicks(999)));
    assert!(!ladder.is_valid_tick(PriceTicks(1_003)));
    assert!(ladder.is_valid_tick(PriceTicks(1_005)));
    assert!(!ladder.is_valid_tick(PriceTicks(10_010)));
    assert!(ladder.is_valid_tick(PriceTicks(10_025)));
    Ok(())
}

#[test]
fn sim_clock_enforces_monotonicity_while_manual_clock_allows_reset() {
    let mut sim = SimClock::new(UnixNanos(1_000));
    sim.advance_to(UnixNanos(2_500));
    assert_eq!(sim.now_ns(), UnixNanos(2_500));
    sim.advance_to(UnixNanos(1_500)); // ignored backward jump
    assert_eq!(sim.now_ns(), UnixNanos(2_500));

    let mut man = ManualClock::new(UnixNanos(5_000));
    man.set(UnixNanos(500));
    assert_eq!(man.now_ns(), UnixNanos(500));
}

#[test]
fn validation_report_accumulates_all_issues_before_failing() {
    let mut rep = ValidationReport::new();
    assert!(rep.is_empty());
    rep.push("field_a", "must be > 0");
    rep.push("field_b", "cannot be NaN");
    let res = rep.into_result();
    assert!(matches!(res, Err(Error::Validation(r)) if r.issues.len() == 2));
}

#[test]
fn civil_date_validates_gregorian_leap_year_rules() {
    assert!(CivilDate::from_ymd(2024, 2, 29).is_ok()); // divisible by 4
    assert!(CivilDate::from_ymd(2000, 2, 29).is_ok()); // divisible by 400
    assert!(CivilDate::from_ymd(1900, 2, 29).is_err()); // century not div by 400
    assert!(CivilDate::from_ymd(2026, 2, 29).is_err());
    assert!(CivilDate::from_ymd(2026, 13, 1).is_err());
    assert!(CivilDate::from_ymd(2026, 4, 31).is_err());
}

#[test]
fn good_friday_and_monthly_opex_third_friday_match_known_years() -> Result<()> {
    assert_eq!(good_friday(2024), CivilDate::from_ymd(2024, 3, 29)?);
    assert_eq!(good_friday(2025), CivilDate::from_ymd(2025, 4, 18)?);
    assert_eq!(good_friday(2026), CivilDate::from_ymd(2026, 4, 3)?);
    assert_eq!(good_friday(2027), CivilDate::from_ymd(2027, 3, 26)?);

    assert_eq!(
        third_friday_of_month(2026, 3),
        CivilDate::from_ymd(2026, 3, 20)?
    );
    assert_eq!(
        third_friday_of_month(2026, 12),
        CivilDate::from_ymd(2026, 12, 18)?
    );
    Ok(())
}

#[test]
fn us_eastern_dst_transitions_at_exact_march_and_november_utc_hours() -> Result<()> {
    // 2026 DST starts Sunday March 8 at 07:00 UTC (02:00 EST -> 03:00 EDT)
    let mar8 = CivilDate::from_ymd(2026, 3, 8)?.midnight_utc_ns();
    let before_spring = mar8.saturating_add_ns((7 * 3600 - 1) * 1_000_000_000);
    let at_spring = mar8.saturating_add_ns(7 * 3600 * 1_000_000_000);
    assert_eq!(us_eastern_utc_offset_secs(before_spring), -18_000);
    assert_eq!(us_eastern_utc_offset_secs(at_spring), -14_400);

    // 2026 DST ends Sunday November 1 at 06:00 UTC (02:00 EDT -> 01:00 EST)
    let nov1 = CivilDate::from_ymd(2026, 11, 1)?.midnight_utc_ns();
    let before_fall = nov1.saturating_add_ns((6 * 3600 - 1) * 1_000_000_000);
    let at_fall = nov1.saturating_add_ns(6 * 3600 * 1_000_000_000);
    assert_eq!(us_eastern_utc_offset_secs(before_fall), -14_400);
    assert_eq!(us_eastern_utc_offset_secs(at_fall), -18_000);
    Ok(())
}

#[test]
fn nyse_early_close_shortens_regular_session_to_1300_et() -> Result<()> {
    // Thursday Dec 24, 2026 is Christmas Eve weekday (EST, UTC-5):
    // 17:30 UTC = 12:30 EST -> Continuous
    // 18:30 UTC = 13:30 EST -> PostClose (since regular session ended at 13:00 EST!)
    let dec24 = CivilDate::from_ymd(2026, 12, 24)?;
    assert!(is_nyse_early_close(dec24));
    assert!(!is_nyse_holiday(dec24));

    let base = dec24.midnight_utc_ns();
    let at_1230_est = base.saturating_add_ns((17 * 3600 + 30 * 60) * 1_000_000_000);
    let at_1259_30_est = base.saturating_add_ns((17 * 3600 + 59 * 60 + 30) * 1_000_000_000);
    let at_1330_est = base.saturating_add_ns((18 * 3600 + 30 * 60) * 1_000_000_000);
    assert_eq!(
        ExchangeCalendar::UsEquitiesNyse.session_phase_at(at_1230_est),
        SessionPhase::Continuous
    );
    assert_eq!(
        ExchangeCalendar::UsEquitiesNyse.session_phase_at(at_1259_30_est),
        SessionPhase::ClosingAuction
    );
    assert_eq!(
        ExchangeCalendar::UsEquitiesNyse.session_phase_at(at_1330_est),
        SessionPhase::Closed
    );
    Ok(())
}

#[test]
fn cme_globex_fx_24x5_and_crypto_24x7_calendars_enforce_venue_schedules() -> Result<()> {
    // Wednesday 2026-06-17 in EDT (UTC-4): 17:15 EDT = 21:15 UTC -> CME daily maintenance halt!
    let wed = CivilDate::from_ymd(2026, 6, 17)?.midnight_utc_ns();
    let cme_halt = wed.saturating_add_ns((21 * 3600 + 15 * 60) * 1_000_000_000);
    assert_eq!(
        ExchangeCalendar::CmeGlobex.session_phase_at(cme_halt),
        SessionPhase::MaintenanceHalt
    );
    assert!(!SessionPhase::MaintenanceHalt.accepts_orders());

    // Saturday 2026-06-20 12:00 UTC: FX closed, Crypto continuous!
    let sat_noon = CivilDate::from_ymd(2026, 6, 20)?
        .midnight_utc_ns()
        .saturating_add_ns(12 * 3600 * 1_000_000_000);
    assert_eq!(
        ExchangeCalendar::Fx24x5.session_phase_at(sat_noon),
        SessionPhase::Closed
    );
    assert_eq!(
        ExchangeCalendar::Crypto24x7.session_phase_at(sat_noon),
        SessionPhase::Continuous
    );
    Ok(())
}

#[test]
fn luld_price_bands_update_on_one_percent_shift_and_trip_15s_pause() -> Result<()> {
    let mut luld =
        LuldPriceBands::new(PriceTicks(10_000), Bps::from_whole_bps(500), 15_000_000_000)?;
    assert_eq!(luld.bands(), (PriceTicks(9_500), PriceTicks(10_500)));
    assert!(luld.is_order_within_bands(Side::Buy, PriceTicks(10_500)));
    assert!(!luld.is_order_within_bands(Side::Buy, PriceTicks(10_501)));
    assert!(!luld.is_order_within_bands(Side::Sell, PriceTicks(9_499)));

    // < 1% drift does not shift bands; >= 1% shifts bands
    luld.update_rolling_mean(PriceTicks(10_050));
    assert_eq!(luld.bands().0, PriceTicks(9_500));
    luld.update_rolling_mean(PriceTicks(10_200));
    assert_eq!(luld.bands(), (PriceTicks(9_690), PriceTicks(10_710)));

    // Limit state entered at t=1s; not paused at t=10s; paused at t=16s!
    assert!(!luld.on_bbo_tick(
        PriceTicks(10_710),
        PriceTicks(10_720),
        UnixNanos(1_000_000_000)
    ));
    assert!(!luld.on_bbo_tick(
        PriceTicks(10_710),
        PriceTicks(10_720),
        UnixNanos(10_000_000_000)
    ));
    assert!(luld.on_bbo_tick(
        PriceTicks(10_710),
        PriceTicks(10_720),
        UnixNanos(16_000_000_000)
    ));
    Ok(())
}

#[test]
fn reg_sho_rule_201_ssr_trips_at_minus_ten_percent_and_requires_uptick_above_nbb() -> Result<()> {
    assert!(RegShoSsrState::new(PriceTicks(0)).is_err());
    let mut ssr = RegShoSsrState::new(PriceTicks(10_000))?;
    let end_ns = UnixNanos(100_000);

    // -9.9% drop does NOT trip SSR
    assert!(!ssr.on_trade_print(PriceTicks(9_010), UnixNanos(1_000), end_ns));
    assert!(ssr.check_short_sale_price(
        true,
        PriceTicks(9_000),
        PriceTicks(9_000),
        UnixNanos(1_000)
    ));

    // -10.0% drop (9_000) trips SSR!
    assert!(ssr.on_trade_print(PriceTicks(9_000), UnixNanos(2_000), end_ns));
    // Short sale AT NBB rejected; short sale 1 tick ABOVE NBB accepted; long sale AT NBB accepted!
    assert!(!ssr.check_short_sale_price(
        true,
        PriceTicks(9_000),
        PriceTicks(9_000),
        UnixNanos(3_000)
    ));
    assert!(ssr.check_short_sale_price(
        true,
        PriceTicks(9_001),
        PriceTicks(9_000),
        UnixNanos(3_000)
    ));
    assert!(ssr.check_short_sale_price(
        false,
        PriceTicks(9_000),
        PriceTicks(9_000),
        UnixNanos(3_000)
    ));
    // After restriction_end_ns, SSR expires automatically
    assert!(ssr.check_short_sale_price(
        true,
        PriceTicks(9_000),
        PriceTicks(9_000),
        UnixNanos(100_001)
    ));
    Ok(())
}

#[test]
fn fee_schedule_and_side_signs_behave_symmetrically() {
    assert_eq!(Side::Buy.sign(), 1);
    assert_eq!(Side::Sell.sign(), -1);
    assert_eq!(Side::Buy.opposite(), Side::Sell);
    let sched = FeeSchedule {
        maker_bps: Bps(-20),
        taker_bps: Bps(30),
    };
    assert!((sched.rate_for(LiquidityRole::Maker) + 0.0002).abs() < 1e-12);
    assert!((sched.rate_for(LiquidityRole::Taker) - 0.0003).abs() < 1e-12);
    assert_eq!(AssetClass::Equity, AssetClass::Equity);
}

proptest! {
    #[test]
    fn civil_date_epoch_days_bijection_holds_across_centuries(days in -36_500_i64..150_000_i64) {
        let date = CivilDate::from_epoch_days(days);
        prop_assert_eq!(date.to_epoch_days(), days);
        let reparsed = CivilDate::from_ymd(date.year, date.month, date.day);
        prop_assert_eq!(reparsed.ok(), Some(date));
    }

    #[test]
    fn tick_scale_decimal_conversion_is_exact_and_linear(
        ticks in -1_000_000_i64..1_000_000_i64,
        lots in 1_i64..50_000_i64,
        decimals in 0_u32..6_u32,
    ) {
        if let Ok(scale) = TickScale::standard_decimals(decimals) {
            let px = scale.ticks_to_decimal(PriceTicks(ticks));
            let qty = scale.lots_to_decimal(LotQty(lots));
            prop_assert_eq!(scale.notional_decimal(PriceTicks(ticks), LotQty(lots)), px * qty);
        }
    }
}
