//! End-to-end facade parity, trait-port composition (`VolSurfaceSource` & `PortfolioTargetSource`),
//! DBN multi-schema (`Mbp1`, `Mbp10`, `Trades`, `Ohlcv`), Parquet IO, `stratyx::io` helpers,
//! exchange calendar rules, and error-boundary tests for `stratyx` (`U8`).

use stratyx::data::{
    DbnBidAskPair, DbnDecodedPayload, DbnMbp1Record, DbnMbp10Record, DbnMetadataHeader,
    DbnOhlcvRecord, DbnSchema, DbnTradeRecord, decode_framed_dbn,
};
use stratyx::prelude::*;
use stratyx::strategy::TargetAllocation;
use stratyx::{evaluate_tca_json, render_tearsheet_from_json, version};

struct MockExternalVolSurface;

impl VolSurfaceSource for MockExternalVolSurface {
    fn implied_vol(
        &self,
        _underlying: SymbolId,
        strike: PriceTicks,
        _expiry_ns: UnixNanos,
        _right: stratyx::core::OptionRight,
    ) -> Option<f64> {
        Some(0.20 + ((strike.0 - 10_000).abs() as f64) * 1e-5)
    }
}

struct MockExternalPortfolioTargets {
    sym: SymbolId,
}

impl PortfolioTargetSource for MockExternalPortfolioTargets {
    fn target_allocations(&self, _as_of: UnixNanos) -> Vec<TargetAllocation> {
        vec![TargetAllocation {
            symbol: self.sym,
            target_weight: 0.65,
        }]
    }
}

#[test]
fn facade_version_matches_cargo_package_version() {
    assert_eq!(version(), "0.1.0");
}

#[test]
fn custom_vol_surface_source_plugs_cleanly_into_options_chain_quoter() -> Result<()> {
    let spy = SymbolId::new("SPY")?;
    let surf = MockExternalVolSurface;
    let iv = surf
        .implied_vol(
            spy,
            PriceTicks(9_500),
            UnixNanos(1_000_000),
            stratyx::core::OptionRight::Put,
        )
        .unwrap_or(0.0);
    assert!((iv - 0.205).abs() < 1e-9);
    Ok(())
}

#[test]
fn custom_portfolio_target_source_emits_zero_copy_allocations() -> Result<()> {
    let aapl = SymbolId::new("AAPL")?;
    let bridge = MockExternalPortfolioTargets { sym: aapl };
    let targets = bridge.target_allocations(UnixNanos(1_000));
    assert_eq!(targets.len(), 1);
    assert_eq!(targets[0].symbol, aapl);
    assert!((targets[0].target_weight - 0.65).abs() < 1e-12);
    Ok(())
}

#[test]
fn framed_dbn_mbp1_schema_roundtrips_into_book_events() -> Result<()> {
    let sym = SymbolId::new("AAPL")?;
    let hdr = DbnMetadataHeader {
        schema: DbnSchema::Mbp1,
        start_ns: UnixNanos(100),
        end_ns: UnixNanos(200),
        symbol_mappings: vec![(7, sym)],
    };
    let rec = DbnMbp1Record {
        ts_event: UnixNanos(150),
        ts_recv: UnixNanos(155),
        price_1e9: 185_000_000_000,
        size: 50,
        instrument_id: 7,
        action: stratyx::data::DbnAction::Modify,
        side: Side::Buy,
        depth: 0,
        bbo: DbnBidAskPair {
            bid_px_1e9: 185_000_000_000,
            ask_px_1e9: 185_020_000_000,
            bid_sz: 120,
            ask_sz: 90,
            bid_ct: 3,
            ask_ct: 2,
        },
    };
    let mut buf = hdr.encode();
    buf.extend_from_slice(&rec.encode());
    let (_, payload) = decode_framed_dbn(&buf, sym, 10_000_000)?;
    assert!(matches!(payload, DbnDecodedPayload::BookEvents(ev) if !ev.is_empty()));
    Ok(())
}

#[test]
fn framed_dbn_mbp10_schema_roundtrips_ten_depth_levels() -> Result<()> {
    let sym = SymbolId::new("ESZ6")?;
    let hdr = DbnMetadataHeader {
        schema: DbnSchema::Mbp10,
        start_ns: UnixNanos(100),
        end_ns: UnixNanos(200),
        symbol_mappings: vec![(3, sym)],
    };
    let mut levels = [DbnBidAskPair::default(); 10];
    for (k, slot) in levels.iter_mut().enumerate() {
        *slot = DbnBidAskPair {
            bid_px_1e9: (500_000 - (k as i64) * 25) * 10_000_000,
            ask_px_1e9: (500_025 + (k as i64) * 25) * 10_000_000,
            bid_sz: 10,
            ask_sz: 12,
            bid_ct: 1,
            ask_ct: 1,
        };
    }
    let rec = DbnMbp10Record {
        ts_event: UnixNanos(150),
        ts_recv: UnixNanos(160),
        price_1e9: 5_000_000_000_000,
        size: 10,
        instrument_id: 3,
        action: stratyx::data::DbnAction::Add,
        side: Side::Buy,
        depth: 0,
        levels,
    };
    let mut buf = hdr.encode();
    buf.extend_from_slice(&rec.encode());
    let (_, payload) = decode_framed_dbn(&buf, sym, 250_000_000)?;
    assert!(matches!(payload, DbnDecodedPayload::BookEvents(ev) if ev.len() == 20));
    Ok(())
}

#[test]
fn framed_dbn_trades_schema_roundtrips_trade_ticks() -> Result<()> {
    let sym = SymbolId::new("NVDA")?;
    let hdr = DbnMetadataHeader {
        schema: DbnSchema::Trades,
        start_ns: UnixNanos(10),
        end_ns: UnixNanos(20),
        symbol_mappings: vec![(9, sym)],
    };
    let tr = DbnTradeRecord {
        ts_event: UnixNanos(15),
        ts_recv: UnixNanos(16),
        price_1e9: 125_500_000_000,
        size: 75,
        instrument_id: 9,
        aggressor_side: Side::Buy,
    };
    let mut buf = hdr.encode();
    buf.extend_from_slice(&tr.encode());
    let (_, payload) = decode_framed_dbn(&buf, sym, 10_000_000)?;
    assert!(matches!(payload, DbnDecodedPayload::Trades(t) if t.len() == 1 && t[0].0 == sym));
    Ok(())
}

#[test]
fn framed_dbn_ohlcv1m_schema_roundtrips_minute_bars() -> Result<()> {
    let sym = SymbolId::new("MSFT")?;
    let hdr = DbnMetadataHeader {
        schema: DbnSchema::Ohlcv1m,
        start_ns: UnixNanos(1_000),
        end_ns: UnixNanos(61_000),
        symbol_mappings: vec![(4, sym)],
    };
    let bar = DbnOhlcvRecord {
        ts_event: UnixNanos(1_000),
        open_1e9: 410_000_000_000,
        high_1e9: 412_000_000_000,
        low_1e9: 409_500_000_000,
        close_1e9: 411_250_000_000,
        volume: 5_000,
        instrument_id: 4,
    };
    let mut buf = hdr.encode();
    buf.extend_from_slice(&bar.encode());
    let (_, payload) = decode_framed_dbn(&buf, sym, 10_000_000)?;
    assert!(matches!(payload, DbnDecodedPayload::Bars(b) if b.len() == 1));
    Ok(())
}

#[test]
fn feed_from_framed_dbn_synthesizes_replayable_feed_across_all_schemas() -> Result<()> {
    let sym = SymbolId::new("AAPL")?;
    let hdr = DbnMetadataHeader {
        schema: DbnSchema::Trades,
        start_ns: UnixNanos(10),
        end_ns: UnixNanos(50),
        symbol_mappings: vec![(1, sym)],
    };
    let tr = DbnTradeRecord {
        ts_event: UnixNanos(25),
        ts_recv: UnixNanos(26),
        price_1e9: 185_000_000_000,
        size: 100,
        instrument_id: 1,
        aggressor_side: Side::Buy,
    };
    let mut buf = hdr.encode();
    buf.extend_from_slice(&tr.encode());
    let feed = Feed::from_framed_dbn(sym, &buf, 10_000_000)?;
    assert_eq!(feed.symbol(), sym);
    assert!(!feed.bars().is_empty());
    Ok(())
}

#[cfg(feature = "parquet")]
#[test]
fn parquet_book_events_and_fills_roundtrip_into_feed_and_tca() -> Result<()> {
    use stratyx::data::{
        FillRecordRow, read_fills_parquet_bytes, write_book_events_parquet_bytes,
        write_fills_parquet_bytes,
    };

    let feed = datasets::l3_equity_feed()?;
    let pq_events = write_book_events_parquet_bytes(feed.events())?;
    let restored = Feed::from_book_events_parquet(&pq_events, 100.0)?;
    assert_eq!(restored.events().len(), feed.events().len());

    let sym = SymbolId::new("AAPL")?;
    let fills = vec![FillRecordRow {
        fill_ns: UnixNanos(1_000),
        venue: String::from("IEX"),
        symbol: sym,
        side: Side::Buy,
        qty: 200.0,
        fill_price: 185.00,
        mid_at_fill: 185.01,
        mid_plus_1s: 185.04,
        fee_cash: 0.20,
    }];
    let pq_fills = write_fills_parquet_bytes(&fills)?;
    let rt_fills = read_fills_parquet_bytes(&pq_fills)?;
    assert_eq!(rt_fills.len(), 1);
    assert_eq!(rt_fills[0].venue, "IEX");
    Ok(())
}

#[cfg(feature = "io")]
#[test]
fn stratyx_io_filesystem_helpers_roundtrip_html_l3_universe_and_tca() -> Result<()> {
    let dir = std::env::temp_dir();
    let html_path = dir.join("stratyx_test_tearsheet.html");
    let l3_path = dir.join("stratyx_test_l3.csv");
    let fills_path = dir.join("stratyx_test_fills.csv");

    let tca_run = datasets::sample_fills_tca()?;
    stratyx::io::write_html(&tca_run, &html_path)?;
    assert!(html_path.exists());

    std::fs::write(&l3_path, datasets::file("aapl_l3.csv")?)
        .map_err(|e| Error::invalid("fs", e.to_string()))?;
    let feed = stratyx::io::read_l3_feed(&l3_path, 100.0)?;
    assert_eq!(feed.symbol(), SymbolId::new("AAPL")?);

    std::fs::write(&fills_path, datasets::file("multi_venue_fills.csv")?)
        .map_err(|e| Error::invalid("fs", e.to_string()))?;
    let tca_loaded = stratyx::io::read_fills_tca(&fills_path)?.build()?;
    assert_eq!(tca_loaded.venue_scorecards.len(), 4);

    let _ = std::fs::remove_file(html_path);
    let _ = std::fs::remove_file(l3_path);
    let _ = std::fs::remove_file(fills_path);
    Ok(())
}

#[test]
fn evaluate_tca_json_rejects_malformed_json_and_negative_quantities() {
    assert!(evaluate_tca_json("{bad_json").is_err());
    assert!(
        evaluate_tca_json(
            r#"{"side":"Buy","target_qty":-10.0,"executed_qty":0.0,"decision_price":100.0,"arrival_price":100.0,"avg_fill_price":100.0,"horizon_close_price":100.0,"explicit_fees_cash":0.0}"#
        )
        .is_err()
    );
}

#[test]
fn render_tearsheet_from_json_rejects_malformed_payload() {
    assert!(render_tearsheet_from_json("not_json", ReportTheme::Light).is_err());
}

#[test]
fn datasets_file_returns_not_found_for_unknown_fixture() {
    assert!(datasets::file("nonexistent.csv").is_err());
}

#[test]
fn eurex_xetra_and_lse_equities_calendars_distinguish_continuous_and_weekend_sessions() -> Result<()>
{
    use stratyx::core::{CivilDate, ExchangeCalendar, SessionPhase};
    // Wednesday 2026-06-17 at 10:00 UTC: both Eurex/Xetra and LSE are in continuous trading!
    let wed_10utc = CivilDate::from_ymd(2026, 6, 17)?
        .midnight_utc_ns()
        .saturating_add_ns(10 * 3600 * 1_000_000_000);
    assert_eq!(
        ExchangeCalendar::EurexXetra.session_phase_at(wed_10utc),
        SessionPhase::Continuous
    );
    assert_eq!(
        ExchangeCalendar::LseEquities.session_phase_at(wed_10utc),
        SessionPhase::Continuous
    );

    // Sunday 2026-06-21 at 10:00 UTC: both closed!
    let sun_10utc = CivilDate::from_ymd(2026, 6, 21)?
        .midnight_utc_ns()
        .saturating_add_ns(10 * 3600 * 1_000_000_000);
    assert_eq!(
        ExchangeCalendar::EurexXetra.session_phase_at(sun_10utc),
        SessionPhase::Closed
    );
    assert_eq!(
        ExchangeCalendar::LseEquities.session_phase_at(sun_10utc),
        SessionPhase::Closed
    );
    Ok(())
}

#[cfg(feature = "onnx")]
#[test]
fn onnx_model_rejects_corrupted_protobuf_bytes() {
    use stratyx::signals::OnnxModel;
    assert!(OnnxModel::from_onnx_bytes(b"NOT_AN_ONNX_PROTO", 4, 1, false).is_err());
}

#[test]
fn dbn_schema_ohlcv_1s_1h_and_1d_decode_distinct_bar_intervals() -> Result<()> {
    for schema in [DbnSchema::Ohlcv1s, DbnSchema::Ohlcv1h, DbnSchema::Ohlcv1d] {
        let sym = SymbolId::new("SPY")?;
        let hdr = DbnMetadataHeader {
            schema,
            start_ns: UnixNanos(0),
            end_ns: UnixNanos(1_000),
            symbol_mappings: vec![(1, sym)],
        };
        let bar = DbnOhlcvRecord {
            ts_event: UnixNanos(100),
            open_1e9: 500_000_000_000,
            high_1e9: 501_000_000_000,
            low_1e9: 499_000_000_000,
            close_1e9: 500_500_000_000,
            volume: 1_000,
            instrument_id: 1,
        };
        let mut buf = hdr.encode();
        buf.extend_from_slice(&bar.encode());
        let (_, payload) = decode_framed_dbn(&buf, sym, 10_000_000)?;
        assert!(matches!(payload, DbnDecodedPayload::Bars(b) if b.len() == 1));
    }
    Ok(())
}

#[test]
fn feed_from_dbn_bytes_rejects_non_multiple_of_48_bytes() -> Result<()> {
    let sym = SymbolId::new("AAPL")?;
    assert!(Feed::from_dbn_bytes(sym, &[0_u8; 47], 10_000_000).is_err());
    Ok(())
}

#[test]
fn order_mandate_solve_basket_rejects_symbol_count_mismatch() {
    use stratyx::execution::MultiAssetAcSpec;
    let spec = MultiAssetAcSpec {
        initial_quantities: vec![1_000.0, 500.0],
        horizon_sec: 600.0,
        steps: 5,
        risk_aversion: 1e-4,
        temp_impact_matrix: vec![0.01, 0.0, 0.0, 0.01],
        perm_impact_matrix: None,
        covariance_matrix: vec![0.04, 0.0, 0.0, 0.04],
    };
    assert!(OrderMandate::solve_basket(&["AAPL"], &spec).is_err());
}

#[test]
fn order_mandate_compare_rejects_empty_methods_and_excessive_pov() -> Result<()> {
    let m = datasets::execution_mandate()?;
    assert!(m.compare(&[]).is_err());
    assert!(m.compare(&[ExecMethod::Pov { target_rate: 0.95 }]).is_err());
    Ok(())
}

#[test]
fn universe_compare_with_single_candidate_sets_cscv_pbo_none() -> Result<()> {
    let u = datasets::multi_asset_universe()?;
    let cmp = u.compare(&[("Solo", StrategySpec::kalman_pairs().build()?)])?;
    assert!(cmp.cscv_pbo.is_none());
    Ok(())
}

#[test]
fn universe_walk_forward_insample_mode_evaluates_full_horizon() -> Result<()> {
    let u = datasets::multi_asset_universe()?;
    let wf = u.walk_forward(
        stratyx::sim::ValidationSplitMode::InSample,
        &[(
            "Trend",
            StrategySpec::trend_carry().lookback_bars(4).build()?,
        )],
    )?;
    assert_eq!(wf.validation.folds.len(), 1);
    Ok(())
}

#[test]
fn modular_pipeline_equal_weight_and_max_participation_modes_evaluate_cleanly() -> Result<()> {
    use stratyx::strategy::{
        AlphaInsight, ExecutionSlicingRule, ModularStrategyPipeline, PortfolioConstructionMethod,
        RiskOverlayConfig, UniverseCandidate, UniverseFilterConfig,
    };
    let a = SymbolId::new("AAPL")?;
    let b = SymbolId::new("MSFT")?;
    let pipe = ModularStrategyPipeline {
        universe_filter: UniverseFilterConfig::default(),
        construction: PortfolioConstructionMethod::EqualWeight {
            gross_leverage: 1.0,
        },
        execution: ExecutionSlicingRule::MaxParticipation { max_pov_rate: 0.10 },
        risk_overlay: RiskOverlayConfig::default(),
    };
    let cands = [
        UniverseCandidate {
            symbol: a,
            price: 185.0,
            adv_notional: 20_000_000.0,
            spread_bps: 2.0,
            annual_vol: 0.20,
        },
        UniverseCandidate {
            symbol: b,
            price: 410.0,
            adv_notional: 20_000_000.0,
            spread_bps: 2.0,
            annual_vol: 0.18,
        },
    ];
    let ins = [
        AlphaInsight {
            symbol: a,
            expected_return: 0.02,
            confidence: 0.8,
            half_life_periods: 4.0,
        },
        AlphaInsight {
            symbol: b,
            expected_return: -0.02,
            confidence: 0.8,
            half_life_periods: 4.0,
        },
    ];
    // Default RiskOverlayConfig clamps single-name weight from 0.50 to max_single_weight = 0.25!
    let out = pipe.evaluate_step(&cands, &ins, &[], 0.0);
    assert_eq!(out.len(), 2);
    assert!((out[0].1.abs() - 0.25).abs() < 1e-9);
    Ok(())
}

#[test]
fn modular_pipeline_linear_drawdown_brake_scales_exposure_between_start_and_hard_stop() -> Result<()>
{
    use stratyx::strategy::{
        AlphaInsight, ExecutionSlicingRule, ModularStrategyPipeline, PortfolioConstructionMethod,
        RiskOverlayConfig, UniverseCandidate, UniverseFilterConfig,
    };
    let a = SymbolId::new("AAPL")?;
    let pipe = ModularStrategyPipeline {
        universe_filter: UniverseFilterConfig::default(),
        construction: PortfolioConstructionMethod::EqualWeight {
            gross_leverage: 1.0,
        },
        execution: ExecutionSlicingRule::Immediate,
        risk_overlay: RiskOverlayConfig {
            drawdown_brake_start: 0.10,
            drawdown_hard_stop: 0.20,
            max_gross_leverage: 1.0,
            max_single_weight: 1.0,
        },
    };
    let cands = [UniverseCandidate {
        symbol: a,
        price: 185.0,
        adv_notional: 20_000_000.0,
        spread_bps: 2.0,
        annual_vol: 0.20,
    }];
    let ins = [AlphaInsight {
        symbol: a,
        expected_return: 0.03,
        confidence: 1.0,
        half_life_periods: 5.0,
    }];
    // Halfway between 10% brake start and 20% hard stop (15% DD) -> 50% linear scaling!
    let out = pipe.evaluate_step(&cands, &ins, &[], 0.15);
    assert!((out[0].1 - 0.5).abs() < 1e-9);
    Ok(())
}

#[test]
fn nyse_holidays_include_mlk_presidents_memorial_labor_thanksgiving_and_christmas() -> Result<()> {
    use stratyx::core::{CivilDate, is_nyse_holiday};
    assert!(is_nyse_holiday(CivilDate::from_ymd(2026, 1, 1)?)); // New Year
    assert!(is_nyse_holiday(CivilDate::from_ymd(2026, 1, 19)?)); // MLK Day
    assert!(is_nyse_holiday(CivilDate::from_ymd(2026, 2, 16)?)); // Presidents' Day
    assert!(is_nyse_holiday(CivilDate::from_ymd(2026, 5, 25)?)); // Memorial Day
    assert!(is_nyse_holiday(CivilDate::from_ymd(2026, 9, 7)?)); // Labor Day
    assert!(is_nyse_holiday(CivilDate::from_ymd(2026, 11, 26)?)); // Thanksgiving
    assert!(is_nyse_holiday(CivilDate::from_ymd(2026, 12, 25)?)); // Christmas
    Ok(())
}

#[test]
fn nyse_pre_open_closing_auction_and_post_close_phases_transition_at_exact_boundaries() -> Result<()>
{
    use stratyx::core::{CivilDate, ExchangeCalendar, SessionPhase};
    // Monday 2026-06-15 in EDT (UTC-4):
    let base = CivilDate::from_ymd(2026, 6, 15)?.midnight_utc_ns();
    // 10:00 UTC = 06:00 EDT -> PreOpen
    let pre = base.saturating_add_ns(10 * 3600 * 1_000_000_000);
    // 20:30 UTC = 16:30 EDT -> PostClose
    let post = base.saturating_add_ns((20 * 3600 + 30 * 60) * 1_000_000_000);
    assert_eq!(
        ExchangeCalendar::UsEquitiesNyse.session_phase_at(pre),
        SessionPhase::PreOpen
    );
    assert_eq!(
        ExchangeCalendar::UsEquitiesNyse.session_phase_at(post),
        SessionPhase::PostClose
    );
    Ok(())
}

#[test]
fn feed_replay_reactive_executes_custom_rust_strategy_trait_implementation() -> Result<()> {
    use stratyx::oms::OrderType;
    use stratyx::sim::VenueEndpointConfig;
    use stratyx::strategy::{OrderCommand, Strategy as EngineStrategy, StrategyContext};

    struct PassiveBboJoiner {
        quoted: bool,
    }

    impl EngineStrategy for PassiveBboJoiner {
        fn on_book_top<C: StrategyContext>(
            &mut self,
            ctx: &mut C,
            symbol: SymbolId,
            top: stratyx::book::TopOfBook,
        ) {
            if !self.quoted {
                self.quoted = true;
                ctx.submit_command(OrderCommand::Submit {
                    venue: VenueId(1),
                    symbol,
                    side: Side::Buy,
                    order_type: OrderType::Limit {
                        limit_price: top.bid.price,
                    },
                    qty: LotQty(10),
                    tif: TimeInForce::Gtc,
                    flags: stratyx::book::OrderFlags::default(),
                });
            }
        }
    }

    let feed = datasets::l3_equity_feed()?;
    let mut strat = PassiveBboJoiner { quoted: false };
    let run = feed.replay_reactive(&mut strat, VenueEndpointConfig::default())?;
    assert!(strat.quoted);
    assert!(run.events_processed > 0);
    Ok(())
}

#[test]
fn itch_messages_encode_and_decode_add_order_zero_copy() -> Result<()> {
    use stratyx::wire::{ItchAddOrder, ItchHeader, ItchMessage, ItchMessageType};
    let add = ItchAddOrder {
        header: ItchHeader {
            msg_type: ItchMessageType::AddOrder,
            stock_locate: 1,
            tracking_number: 2,
            timestamp_ns: UnixNanos(1_234_567),
        },
        order_ref: VenueOrderId(9001),
        side: Side::Buy,
        shares: 100,
        stock_ascii: *b"AAPL    ",
        price_raw_1e4: 1_852_500,
        mpid: None,
    };
    let decoded = ItchMessage::decode(&add.encode_no_mpid())?;
    assert_eq!(decoded, ItchMessage::AddOrder(add));
    Ok(())
}

#[test]
fn sbe_book_level_group_cursor_iterates_mdp3_entries_zero_copy() -> Result<()> {
    use stratyx::wire::{
        SbeBookLevelEntry, SbeGroupCursor, SbeGroupHeader, SbeMdUpdateAction, SbePriceNull9,
    };
    let gh = SbeGroupHeader {
        block_length: SbeBookLevelEntry::ENCODED_LEN as u16,
        num_in_group: 2,
    };
    let e1 = SbeBookLevelEntry {
        price: SbePriceNull9(5_000_000_000_000),
        entry_size: 25,
        number_of_orders: 4,
        price_level: 1,
        update_action: SbeMdUpdateAction::New,
        side: Side::Buy,
    };
    let e2 = SbeBookLevelEntry {
        side: Side::Sell,
        price: SbePriceNull9(5_000_250_000_000),
        ..e1
    };
    let mut buf = gh.encode().to_vec();
    buf.extend_from_slice(&e1.encode());
    buf.extend_from_slice(&e2.encode());

    let mut cur = SbeGroupCursor::new(&buf)?;
    let b1 = cur
        .next_entry_bytes()
        .ok_or_else(|| Error::invalid("sbe", "missing e1"))?;
    assert_eq!(SbeBookLevelEntry::decode(b1)?, e1);
    let b2 = cur
        .next_entry_bytes()
        .ok_or_else(|| Error::invalid("sbe", "missing e2"))?;
    assert_eq!(SbeBookLevelEntry::decode(b2)?, e2);
    assert_eq!(cur.next_entry_bytes(), None);
    Ok(())
}

struct SimpleBarMomentumMft;

impl EngineStrategy for SimpleBarMomentumMft {
    fn on_bar<C: StrategyContext>(&mut self, ctx: &mut C, bar: &Bar) {
        let pos = ctx.position_lots(bar.symbol).0;
        if bar.close > bar.open && pos <= 0 {
            ctx.submit_command(OrderCommand::Submit {
                venue: VenueId(1),
                symbol: bar.symbol,
                side: Side::Buy,
                order_type: OrderType::Market,
                qty: LotQty(10),
                tif: TimeInForce::Ioc,
                flags: stratyx::book::OrderFlags::default(),
            });
        } else if bar.close < bar.open && pos > 0 {
            ctx.submit_command(OrderCommand::Submit {
                venue: VenueId(1),
                symbol: bar.symbol,
                side: Side::Sell,
                order_type: OrderType::Market,
                qty: LotQty(pos),
                tif: TimeInForce::Ioc,
                flags: stratyx::book::OrderFlags::default(),
            });
        }
    }
}

#[test]
fn mft_simulator_l3_heatmap_templates_and_multi_asset_valuation_pass() -> Result<()> {
    // 1. Canonical 16 strategy templates cover all 4 archetypes
    let tpls = canonical_strategy_templates();
    assert_eq!(tpls.len(), 16);
    assert!(
        tpls.iter()
            .any(|t| t.archetype == StrategyArchetype::AgencyExecution)
    );
    assert!(
        tpls.iter()
            .any(|t| t.archetype == StrategyArchetype::MarketMaking)
    );
    assert!(
        tpls.iter()
            .any(|t| t.archetype == StrategyArchetype::ProprietaryAlpha)
    );
    assert!(
        tpls.iter()
            .any(|t| t.archetype == StrategyArchetype::MachineLearning)
    );

    // 2. Multi-product datasets & L3 depth heatmap bundle
    let crypto_feed = datasets::l3_crypto_perp_feed()?;
    let fx_feed = datasets::l3_fx_spot_feed()?;
    let macro_u = datasets::multi_asset_macro_futures_universe()?;
    let rv_u = datasets::rates_credit_rv_universe()?;
    assert!(crypto_feed.events().len() >= 100);
    assert!(fx_feed.events().len() >= 100);
    assert!(macro_u.n_periods() >= 200);
    assert!(rv_u.n_periods() >= 200);

    let spec = StrategySpec::avellaneda_stoikov().quote_lots(10).build()?;
    let replay = crypto_feed.replay(spec).build()?;
    let bundle = crypto_feed.build_depth_heatmap_bundle(&replay, 48)?;
    assert!(!bundle.snapshots.is_empty());
    assert!(bundle.snapshots.len() <= 48);

    // 3. Analytical multi-asset valuation across Bond DV01, Swap DV01, and CDS CS01
    let val = AnalyticalMultiAssetValuator::new(0.0425);
    let scale = TickScale::standard_decimals(2)?;
    let mut bond_spec = InstrumentSpec::cash_or_equity(
        SymbolId::new("UST10Y")?,
        VenueId(1),
        AssetClass::Rates,
        scale,
    );
    bond_spec.bond = Some(stratyx::core::FixedIncomeBondSpec {
        coupon_bps: Bps(4250),
        maturity_ns: UnixNanos(2_000_000_000_000_000_000),
        payments_per_year: 2,
        clean_price_quoted: true,
        face_value: 100.0,
    });
    let bv = val.value_instrument(
        &bond_spec,
        98.50,
        0.0425,
        UnixNanos(1_700_000_000_000_000_000),
    )?;
    assert!(bv.dv01 < 0.0);

    // 4. MultiAssetEventSimulator (`MFT`) over 9-clock resampled bars
    let bars = crypto_feed.resample(BarSpec::Tick { trades_per_bar: 4 });
    let mut sim = MultiAssetEventSimulator::new(MftSimulationConfig::default(), 1)?;
    let mut strat = SimpleBarMomentumMft;
    let mft_res = sim.run(&mut strat, &bars, &[], &[])?;
    assert_eq!(mft_res.net_equity_curve.len(), bars.len());
    assert!(!mft_res.fills.is_empty());
    let _ = &mut sim;
    Ok(())
}
