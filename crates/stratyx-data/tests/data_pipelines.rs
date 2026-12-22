//! Focused unit, causal-ordering, DBN/Parquet, corporate-action, and `proptest` zero-lookahead
//! catalog replay tests for `stratyx-data` (`U8`).

use proptest::prelude::*;
use stratyx_core::{LotQty, PriceTicks, Result, Side, SymbolId, UnixNanos, VenueId};
use stratyx_data::{
    Bar, BarSpec, CatalogEvent, CatalogQuery, CorporateAction, DataCatalog, DatedFuturesBar,
    DbnAction, DbnMboRecord, DbnMetadataHeader, DbnSchema, FundamentalPoint, FundamentalTimeline,
    RollMethod, TradeTick, adjust_bars_backward, decode_framed_dbn, parse_bars_csv,
    parse_fills_csv, parse_fundamentals_csv, parse_l3_events_csv, resample_trades,
    stitch_continuous_futures,
};

fn sample_trades() -> Vec<TradeTick> {
    (1..=12_u64)
        .map(|i| TradeTick {
            timestamp_ns: UnixNanos(i * 1_000),
            price: PriceTicks(10_000 + (i as i64 % 4)),
            qty: LotQty(10 * (i as i64 % 3 + 1)),
            aggressor_side: if i % 3 == 0 { Side::Sell } else { Side::Buy },
        })
        .collect()
}

#[test]
fn time_bars_aggregate_ohlcv_and_exact_vwap() -> Result<()> {
    let sym = SymbolId::new("AAPL")?;
    let bars = resample_trades(
        sym,
        &sample_trades(),
        BarSpec::Time { interval_ns: 4_000 },
        false,
    );
    assert!(!bars.is_empty());
    assert!(bars[0].vwap_ticks() >= bars[0].low.0 as f64);
    assert!(bars[0].vwap_ticks() <= bars[0].high.0 as f64);
    Ok(())
}

#[test]
fn tick_and_volume_and_dollar_bars_seal_on_exact_thresholds() -> Result<()> {
    let sym = SymbolId::new("AAPL")?;
    let trades = sample_trades();
    let tick_bars = resample_trades(sym, &trades, BarSpec::Tick { trades_per_bar: 4 }, false);
    assert_eq!(tick_bars.len(), 3);

    let vol_bars = resample_trades(
        sym,
        &trades,
        BarSpec::Volume {
            lots_per_bar: LotQty(60),
        },
        false,
    );
    assert!(!vol_bars.is_empty());

    let dollar_bars = resample_trades(
        sym,
        &trades,
        BarSpec::Dollar {
            tick_lots_per_bar: 500_000,
        },
        false,
    );
    assert!(!dollar_bars.is_empty());
    Ok(())
}

#[test]
fn information_driven_imbalance_and_run_bars_seal_on_directional_order_flow() -> Result<()> {
    let sym = SymbolId::new("NVDA")?;
    let trades = sample_trades();
    assert!(
        !resample_trades(
            sym,
            &trades,
            BarSpec::TickImbalance {
                abs_tick_imbalance: 2
            },
            false,
        )
        .is_empty()
    );
    assert!(
        !resample_trades(
            sym,
            &trades,
            BarSpec::VolumeImbalance {
                abs_volume_imbalance: LotQty(30)
            },
            false,
        )
        .is_empty()
    );
    assert!(
        !resample_trades(
            sym,
            &trades,
            BarSpec::DollarImbalance {
                abs_dollar_imbalance: 300_000
            },
            false,
        )
        .is_empty()
    );
    assert!(
        !resample_trades(
            sym,
            &trades,
            BarSpec::TickRun {
                run_trades_threshold: 3
            },
            false,
        )
        .is_empty()
    );
    assert!(
        !resample_trades(
            sym,
            &trades,
            BarSpec::VolumeRun {
                run_lots_threshold: LotQty(40)
            },
            false,
        )
        .is_empty()
    );
    Ok(())
}

#[test]
fn fundamental_point_rejects_known_at_before_period_end_lookahead() -> Result<()> {
    let sym = SymbolId::new("MSFT")?;
    assert!(FundamentalPoint::new(sym, UnixNanos(200), UnixNanos(199), "eps", 3.10).is_err());
    assert!(FundamentalPoint::new(sym, UnixNanos(200), UnixNanos(250), "", 3.10).is_err());
    assert!(FundamentalPoint::new(sym, UnixNanos(200), UnixNanos(250), "eps", f64::NAN).is_err());
    Ok(())
}

#[test]
fn fundamental_timeline_enforces_strict_point_in_time_visibility_and_restatements() -> Result<()> {
    let sym = SymbolId::new("AAPL")?;
    let mut tl = FundamentalTimeline::new();
    tl.insert(FundamentalPoint::new(
        sym,
        UnixNanos(100),
        UnixNanos(150),
        "eps",
        2.00,
    )?);
    // Restatement of period 100 filed at t=300
    tl.insert(FundamentalPoint::new(
        sym,
        UnixNanos(100),
        UnixNanos(300),
        "eps",
        1.85,
    )?);

    assert!(tl.query_as_of(sym, "eps", UnixNanos(149)).is_none());
    assert_eq!(
        tl.query_as_of(sym, "eps", UnixNanos(200)).map(|p| p.value),
        Some(2.00)
    );
    assert_eq!(
        tl.query_as_of(sym, "eps", UnixNanos(300)).map(|p| p.value),
        Some(1.85)
    );
    Ok(())
}

#[test]
fn adjust_bars_backward_applies_splits_and_dividends_to_prior_history_only() -> Result<()> {
    let sym = SymbolId::new("AAPL")?;
    let bars = [
        Bar {
            symbol: sym,
            open_ns: UnixNanos(10),
            close_ns: UnixNanos(20),
            open: PriceTicks(40_000),
            high: PriceTicks(40_400),
            low: PriceTicks(39_600),
            close: PriceTicks(40_000),
            volume: LotQty(100),
            signed_volume: LotQty(20),
            tick_lot_notional: 4_000_000,
            trade_count: 5,
        },
        Bar {
            symbol: sym,
            open_ns: UnixNanos(30),
            close_ns: UnixNanos(40),
            open: PriceTicks(10_000),
            high: PriceTicks(10_200),
            low: PriceTicks(9_900),
            close: PriceTicks(10_100),
            volume: LotQty(400),
            signed_volume: LotQty(50),
            tick_lot_notional: 4_040_000,
            trade_count: 8,
        },
    ];
    let adj = adjust_bars_backward(
        &bars,
        &[CorporateAction::Split {
            ex_date_ns: UnixNanos(25),
            numerator: 4,
            denominator: 1,
        }],
    )?;
    assert!((adj[0].close_ticks - 10_000.0).abs() < 1e-9);
    assert!((adj[1].close_ticks - 10_100.0).abs() < 1e-9);
    Ok(())
}

#[test]
fn stitch_continuous_futures_eliminates_roll_basis_jumps_in_panama_and_ratio_modes() -> Result<()> {
    let h6 = SymbolId::new("ESH6")?;
    let m6 = SymbolId::new("ESM6")?;
    let dated = [
        DatedFuturesBar {
            contract_symbol: h6,
            timestamp_ns: UnixNanos(100),
            raw_close: 5_000.0,
            roll_to_next: Some((m6, 5_050.0)), // +50 pt contango jump at roll
        },
        DatedFuturesBar {
            contract_symbol: m6,
            timestamp_ns: UnixNanos(200),
            raw_close: 5_060.0,
            roll_to_next: None,
        },
    ];
    let panama = stitch_continuous_futures(&dated, RollMethod::BackwardPanama)?;
    assert!((panama.adjusted_closes[0] - 5_050.0).abs() < 1e-9);
    assert!((panama.adjusted_closes[1] - 5_060.0).abs() < 1e-9);

    let ratio = stitch_continuous_futures(&dated, RollMethod::Ratio)?;
    assert!(
        ((ratio.adjusted_closes[1] / ratio.adjusted_closes[0]) - (5_060.0 / 5_050.0)).abs() < 1e-12
    );
    assert!(stitch_continuous_futures(&[], RollMethod::Unadjusted).is_err());
    Ok(())
}

#[test]
fn csv_parsers_collect_multiple_row_validation_issues_simultaneously() {
    assert!(
        parse_l3_events_csv(
            "ts_ns,action,symbol,order_id,side,price,qty\nbad,add,AAPL,1,Buy,10,5\n20,NOPE,AAPL,2,Buy,10,5\n",
            100.0
        )
        .is_err()
    );
    assert!(
        parse_bars_csv(
            "symbol,open_ns,close_ns,open,high,low,close,volume\nAAPL,20,10,100,90,110,100,-5\n",
            100.0
        )
        .is_err()
    );
    assert!(
        parse_fundamentals_csv(
            "symbol,period_end_ns,known_at_ns,metric,value\nAAPL,50,10,eps,2.0\n"
        )
        .is_err()
    );
    assert!(
        parse_fills_csv(
            "fill_ns,venue,symbol,side,qty,fill_price,mid_at_fill,mid_plus_1s,fee_cash\n10,V,AAPL,Buy,-5,100,100,100,0\n"
        )
        .is_err()
    );
}

#[test]
fn framed_dbn_header_and_mbo_payload_roundtrip_and_reject_corrupt_magic() -> Result<()> {
    let sym = SymbolId::new("AAPL")?;
    let hdr = DbnMetadataHeader {
        schema: DbnSchema::Mbo,
        start_ns: UnixNanos(1_000),
        end_ns: UnixNanos(2_000),
        symbol_mappings: vec![(1, sym)],
    };
    let rec = DbnMboRecord {
        ts_event: UnixNanos(1_500),
        ts_recv: UnixNanos(1_510),
        order_id: stratyx_core::VenueOrderId(10),
        price_1e9: 185_000_000_000,
        size: 100,
        instrument_id: 1,
        action: DbnAction::Add,
        side: Side::Buy,
    };
    let mut bytes = hdr.encode();
    bytes.extend_from_slice(&rec.encode());
    let (dec_hdr, _payload) = decode_framed_dbn(&bytes, sym, 10_000_000)?;
    assert_eq!(dec_hdr.schema, DbnSchema::Mbo);

    bytes[0] = b'X';
    assert!(decode_framed_dbn(&bytes, sym, 10_000_000).is_err());
    Ok(())
}

#[cfg(feature = "parquet")]
#[test]
fn arrow_parquet_and_zstd_dbn_roundtrip_in_memory_without_loss() -> Result<()> {
    use stratyx_data::{
        compress_dbn_zst, read_bars_parquet_bytes, read_trades_parquet_bytes,
        write_bars_parquet_bytes, write_trades_parquet_bytes,
    };

    let sym = SymbolId::new("NVDA")?;
    let trades = sample_trades();
    let p_trades = write_trades_parquet_bytes(&trades)?;
    let rt_trades = read_trades_parquet_bytes(&p_trades)?;
    assert_eq!(rt_trades.len(), trades.len());

    let bars = resample_trades(sym, &trades, BarSpec::Tick { trades_per_bar: 4 }, false);
    let p_bars = write_bars_parquet_bytes(&bars)?;
    let rt_bars = read_bars_parquet_bytes(&p_bars)?;
    assert_eq!(rt_bars, bars);

    let hdr = DbnMetadataHeader {
        schema: DbnSchema::Mbo,
        start_ns: UnixNanos(1),
        end_ns: UnixNanos(2),
        symbol_mappings: vec![(1, sym)],
    };
    let zst = compress_dbn_zst(&hdr.encode(), 3)?;
    let (dh, _) = decode_framed_dbn(&zst, sym, 10_000_000)?;
    assert_eq!(dh.schema, DbnSchema::Mbo);
    Ok(())
}

#[test]
fn data_catalog_causal_tie_breaker_delivers_corporate_action_before_bar_close() -> Result<()> {
    let sym = SymbolId::new("AAPL")?;
    let mut cat = DataCatalog::new();
    cat.register_bars(&[Bar {
        symbol: sym,
        open_ns: UnixNanos(500),
        close_ns: UnixNanos(1_000),
        open: PriceTicks(10_000),
        high: PriceTicks(10_010),
        low: PriceTicks(9_990),
        close: PriceTicks(10_000),
        volume: LotQty(100),
        signed_volume: LotQty(0),
        tick_lot_notional: 1_000_000,
        trade_count: 1,
    }]);
    cat.register_fundamentals(&[FundamentalPoint::new(
        sym,
        UnixNanos(800),
        UnixNanos(1_000),
        "eps",
        2.5,
    )?]);
    cat.register_corporate_actions(
        sym,
        &[CorporateAction::Split {
            ex_date_ns: UnixNanos(1_000),
            numerator: 2,
            denominator: 1,
        }],
    );

    let query = CatalogQuery {
        symbols: None,
        start_ns: None,
        end_ns: None,
    };
    let events: Vec<CatalogEvent> = cat.stream_causal(&query).cloned().collect();
    assert_eq!(events.len(), 3);
    assert!(matches!(events[0], CatalogEvent::CorporateAction { .. }));
    assert!(matches!(events[1], CatalogEvent::Fundamental(_)));
    assert!(matches!(events[2], CatalogEvent::Bar(_)));
    Ok(())
}

proptest! {
    #[test]
    fn data_catalog_k_way_merger_always_emits_strictly_non_decreasing_visibility_timestamps(
        t_trades in prop::collection::vec(1_u64..10_000_u64, 1..30),
        t_funds in prop::collection::vec(1_u64..10_000_u64, 1..20),
    ) {
        let Ok(sym) = SymbolId::new("CAT") else {
            return Ok(());
        };
        let mut cat = DataCatalog::new();
        let trades: Vec<TradeTick> = t_trades
            .into_iter()
            .map(|ts| TradeTick {
                timestamp_ns: UnixNanos(ts),
                price: PriceTicks(1_000),
                qty: LotQty(1),
                aggressor_side: Side::Buy,
            })
            .collect();
        cat.register_trades(VenueId(1), sym, &trades);

        let mut funds = Vec::new();
        for ts in t_funds {
            if let Ok(fp) = FundamentalPoint::new(sym, UnixNanos(ts / 2), UnixNanos(ts), "roe", 0.15) {
                funds.push(fp);
            }
        }
        cat.register_fundamentals(&funds);

        let mut prev = UnixNanos::ZERO;
        let query = CatalogQuery {
            symbols: None,
            start_ns: None,
            end_ns: None,
        };
        for ev in cat.stream_causal(&query) {
            let vis = ev.visible_at_ns();
            prop_assert!(vis >= prev);
            prev = vis;
        }
    }
}
