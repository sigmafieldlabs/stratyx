//! Focused market-making, Gatheral SVI, Black-76 & American BAW options, DeFi AMM hedger,
//! 5-stage `ModularStrategyPipeline`, and RL action-shielding tests for `stratyx-strategy` (`U8`).

use stratyx_book::{BookLevel, ConcentratedRange, TopOfBook};
use stratyx_core::{
    Bps, LotQty, OptionContractSpec, OptionRight, PriceTicks, Result, SettlementStyle, SymbolId,
    UnixNanos,
};
use stratyx_data::{OptionChainSnapshot, OptionQuote};
use stratyx_oms::PortfolioGreeks;
use stratyx_strategy::{
    ActionShieldedRlPolicy, AlphaInsight, AsQuoteEngine, AsQuoteParams, ExecutionSlicingRule,
    GlftQuoteEngine, GlftQuoteParams, LeadLagQuoter, ModularStrategyPipeline, OptionsChainQuoter,
    OptionsMmConfig, PerpFundingBasisQuoter, PortfolioConstructionMethod, QuotePair,
    RawRlQuoteAction, RiskOverlayConfig, SviSmileSurface, UniswapV3LpHedgeController,
    UniverseCandidate, UniverseFilterConfig, VolSurfaceSource, american_baw_price,
    apply_quote_hysteresis, black76_price_and_greeks, whalley_wilmott_hedge_band,
};

#[test]
fn avellaneda_stoikov_skews_quotes_down_when_long_and_up_when_short() -> Result<()> {
    let as_eng = AsQuoteEngine::new(AsQuoteParams {
        risk_aversion_gamma: 0.1,
        volatility_ticks_per_sqrt_sec: 2.0,
        intensity_kappa: 1.5,
        horizon_sec: 30.0,
        toxicity_multiplier: 1.0,
    })?;
    let neutral = as_eng.quote(10_000.0, 0.0);
    let long_q = as_eng.quote(10_000.0, 40.0);
    let short_q = as_eng.quote(10_000.0, -40.0);
    assert!(long_q.bid_ticks < neutral.bid_ticks && long_q.ask_ticks < neutral.ask_ticks);
    assert!(short_q.bid_ticks > neutral.bid_ticks && short_q.ask_ticks > neutral.ask_ticks);
    assert!(neutral.ask_ticks > neutral.bid_ticks);
    Ok(())
}

#[test]
fn glft_disables_accumulating_side_at_hard_inventory_cap() -> Result<()> {
    let glft = GlftQuoteEngine::new(GlftQuoteParams {
        gamma: 0.05,
        sigma_ticks: 2.0,
        intensity_a: 1.5,
        kappa: 1.2,
        max_inventory_lots: 100.0,
    })?;
    let (eb_long, ea_long, _) = glft.quote_with_caps(10_000.0, 100.0, 1.0);
    assert!(!eb_long && ea_long);
    let (eb_short, ea_short, _) = glft.quote_with_caps(10_000.0, -100.0, 1.0);
    assert!(eb_short && !ea_short);
    Ok(())
}

#[test]
fn quote_hysteresis_suppresses_sub_threshold_flicker_without_crossing() {
    let prev = QuotePair {
        bid_ticks: PriceTicks(10_000),
        ask_ticks: PriceTicks(10_004),
    };
    let tiny = QuotePair {
        bid_ticks: PriceTicks(10_001),
        ask_ticks: PriceTicks(10_003),
    };
    assert_eq!(apply_quote_hysteresis(Some(prev), tiny, 2), prev);

    let big = QuotePair {
        bid_ticks: PriceTicks(10_005),
        ask_ticks: PriceTicks(10_009),
    };
    assert_eq!(apply_quote_hysteresis(Some(prev), big, 2), big);
}

#[test]
fn black76_satisfies_exact_put_call_parity_and_positive_convexity() {
    let f = 105.0;
    let k = 100.0;
    let t = 0.5;
    let v = 0.24;
    let r = 0.04;
    let call = black76_price_and_greeks(OptionRight::Call, f, k, t, v, r);
    let put = black76_price_and_greeks(OptionRight::Put, f, k, t, v, r);
    let parity_rhs = libm::exp(-r * t) * (f - k);
    assert!(((call.price - put.price) - parity_rhs).abs() < 1e-11);
    assert!(call.gamma > 0.0 && (call.gamma - put.gamma).abs() < 1e-12);
    assert!(call.vega_per_pct > 0.0);
}

#[test]
fn american_baw_matches_european_for_non_dividend_call_and_exceeds_european_for_itm_put() {
    // Non-dividend American Call == European Black-Scholes Call
    let euro_call = black76_price_and_greeks(
        OptionRight::Call,
        100.0 * libm::exp(0.05 * 0.5),
        100.0,
        0.5,
        0.25,
        0.05,
    )
    .price;
    let amer_call = american_baw_price(OptionRight::Call, 100.0, 100.0, 0.5, 0.25, 0.05, 0.0);
    assert!((amer_call - euro_call).abs() < 0.05);

    // Deep-ITM American Put commands strict early-exercise premium above European Put AND >= K - S!
    let euro_put = black76_price_and_greeks(
        OptionRight::Put,
        80.0 * libm::exp(0.08 * 1.0),
        100.0,
        1.0,
        0.20,
        0.08,
    )
    .price;
    let amer_put = american_baw_price(OptionRight::Put, 80.0, 100.0, 1.0, 0.20, 0.08, 0.0);
    assert!(amer_put > euro_put + 0.5 && amer_put >= 20.0);
}

#[test]
fn svi_smile_calibration_fits_equity_skew_and_options_chain_mmp_trips_on_rapid_fills() -> Result<()>
{
    let und = SymbolId::new("SPY")?;
    let quotes = [
        (48_000.0, 0.26),
        (50_000.0, 0.22),
        (52_000.0, 0.19),
        (54_000.0, 0.185),
        (56_000.0, 0.195),
    ];
    let svi = SviSmileSurface::calibrate_from_chain(52_000.0, UnixNanos(0), 0.25, &quotes)?;
    let exp = UnixNanos((0.25 * 365.25 * 86_400.0 * 1e9) as u64);
    let atm_iv = svi
        .implied_vol(und, PriceTicks(52_000), exp, OptionRight::Call)
        .unwrap_or(0.0);
    assert!((atm_iv - 0.19).abs() < 0.03);

    let band = whalley_wilmott_hedge_band(520.0, 0.05, 0.0005, 0.1, 0.99);
    assert!(band > 0.0);

    let mut quoter = OptionsChainQuoter::new(
        OptionsMmConfig {
            min_half_spread_vol: 0.01,
            vega_skew_coeff: 0.001,
            delta_hedge_band_lots: 10.0,
            pin_risk_moneyness_band: 0.01,
            mmp_max_delta_burst: 50.0,
        },
        0.04,
    );
    let snap = OptionChainSnapshot {
        underlying: und,
        timestamp_ns: UnixNanos(1_000),
        underlying_mid_ticks: 52_000.0,
        quotes: vec![OptionQuote {
            option_symbol: SymbolId::new("SPYC520")?,
            contract: OptionContractSpec {
                underlying: und,
                strike_ticks: PriceTicks(52_000),
                expiry_ns: exp,
                right: OptionRight::Call,
                settlement: SettlementStyle::AmericanPhysical,
            },
            bid: PriceTicks(1_500),
            ask: PriceTicks(1_520),
            bid_qty: LotQty(20),
            ask_qty: LotQty(20),
            mark_iv: Some(0.19),
        }],
    };
    let (q1, _) = quoter.quote_chain(&snap, &svi, PortfolioGreeks::default());
    assert_eq!(q1.len(), 1);

    let _ = quoter.record_option_fill_delta(30.0);
    let tripped = quoter.record_option_fill_delta(25.0); // total 55.0 >= mmp_max_delta_burst 50.0 -> MMP tripped!
    assert!(tripped && quoter.is_mmp_tripped());
    let (q_tripped, _) = quoter.quote_chain(&snap, &svi, PortfolioGreeks::default());
    assert!(q_tripped.is_empty());
    Ok(())
}

#[test]
fn lead_lag_perp_funding_uniswap_lp_hedger_and_shielded_rl_behave_consistently() -> Result<()> {
    let ll = LeadLagQuoter::new(1.2, 5.0, 2.0, 0.05);
    let (q, hedge) = ll.quote_and_hedge(10_000.0, 10.0);
    assert!(q.bid_ticks.0 > 11_000 && (hedge + 12.0).abs() < 1e-9);

    let perp = PerpFundingBasisQuoter::new(4.0, 200.0, 50.0);
    let (pq, carry_sig) = perp.quote_and_basis_signal(50_000.0, 50_050.0, 0.0005);
    assert!(pq.ask_ticks > pq.bid_ticks && carry_sig == 1);

    let range = ConcentratedRange::new(1_500.0, 2_500.0, 10_000.0)?;
    let mut lp = UniswapV3LpHedgeController::new(range, 2_000.0, 0.5, 0.15);
    // Tiny spot move inside 0.5 token0 deadband -> 0.0 hedge trade; larger move -> active CEX hedge + realized LVR > 0!
    let (h_tiny, _, _) = lp.on_spot_tick(2_001.0);
    assert_eq!(h_tiny, 0.0);
    let (h_move, _, realized_lvr) = lp.on_spot_tick(2_150.0);
    assert!(h_move.abs() > 0.0 && realized_lvr > 0.0);

    let shield = ActionShieldedRlPolicy::new(LotQty(10), LotQty(50), Bps::from_whole_bps(100));
    let bbo = TopOfBook {
        bid: BookLevel {
            price: PriceTicks(10_000),
            total_qty: LotQty(100),
            order_count: 2,
        },
        ask: BookLevel {
            price: PriceTicks(10_004),
            total_qty: LotQty(100),
            order_count: 2,
        },
    };
    let safe = shield.project(
        bbo,
        LotQty(55), // >= max_inventory 50 -> blocks bid accumulation (bid_qty == 0)!
        RawRlQuoteAction {
            raw_bid_offset_ticks: -5.0, // illegal crossing offset clamped to non-crossing!
            raw_ask_offset_ticks: 500.0, // clamped to collar!
            raw_size_fraction: 1.0,
        },
    );
    assert_eq!(safe.bid_qty, LotQty(0));
    assert_eq!(safe.ask_qty, LotQty(10));
    assert!(safe.quotes.bid_ticks < bbo.ask.price);
    assert!(safe.quotes.ask_ticks > bbo.bid.price && safe.quotes.ask_ticks > safe.quotes.bid_ticks);
    Ok(())
}

#[test]
fn modular_strategy_pipeline_enforces_all_five_stages_and_drawdown_hard_stop() -> Result<()> {
    let aapl = SymbolId::new("AAPL")?;
    let penny = SymbolId::new("PENNY")?;
    let pipe = ModularStrategyPipeline {
        universe_filter: UniverseFilterConfig {
            min_price: 5.0,
            min_adv_notional: 1_000_000.0,
            max_spread_bps: 20.0,
            max_constituents: 10,
        },
        construction: PortfolioConstructionMethod::InverseVolRiskParity {
            target_annual_vol: 0.15,
            max_weight: 0.50,
        },
        execution: ExecutionSlicingRule::TwapSlices { slices: 4 },
        risk_overlay: RiskOverlayConfig {
            drawdown_brake_start: 0.05,
            drawdown_hard_stop: 0.10,
            max_gross_leverage: 1.0,
            max_single_weight: 0.50,
        },
    };
    pipe.validate()?;

    let cands = [
        UniverseCandidate {
            symbol: aapl,
            price: 185.0,
            adv_notional: 50_000_000.0,
            spread_bps: 1.5,
            annual_vol: 0.20,
        },
        UniverseCandidate {
            symbol: penny,
            price: 1.20, // filtered out by Stage 1!
            adv_notional: 50_000_000.0,
            spread_bps: 1.5,
            annual_vol: 0.40,
        },
    ];
    let insights = [AlphaInsight {
        symbol: aapl,
        expected_return: 0.03,
        confidence: 0.9,
        half_life_periods: 5.0,
    }];
    let normal = pipe.evaluate_step(&cands, &insights, &[], 0.01);
    assert_eq!(normal.len(), 1);
    assert_eq!(normal[0].0, aapl);
    assert!((normal[0].2 - normal[0].1 * 0.25).abs() < 1e-9); // 1/4 TWAP child slice!

    // At 12% drawdown (>= 10% hard stop), Stage 5 flattens target weight to 0.0!
    let stopped = pipe.evaluate_step(&cands, &insights, &[(aapl, 0.4)], 0.12);
    assert!(stopped[0].1.abs() < 1e-12);
    Ok(())
}
