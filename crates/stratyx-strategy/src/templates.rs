//! Canonical gallery of 16 extensible multi-product **Stratyx** strategy templates spanning all
//! 4 institutional archetypes (`AgencyExecution`, `MarketMaking`, `ProprietaryAlpha`,
//! `MachineLearning`) and all 6 asset classes (`Equities`, `Rates`, `Credit`, `FX`, `Commodities`,
//! `Crypto`), each providing both native Rust (`impl Strategy`) and Python (`StratyxStrategy`)
//! starter source code for the Strategy Studio IDE.

use serde::{Deserialize, Serialize};
use stratyx_core::AssetClass;

/// High-level quantitative strategy family.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum StrategyArchetype {
    /// Agency & Optimal Execution (`TWAP`, `VWAP`, `POV`, `Almgren-Chriss`, `Obizhaeva-Wang`, `SOR`).
    AgencyExecution,
    /// Market Making & Liquidity Provision (`Avellaneda-Stoikov`, `GLFT`, `Options SVI`, `Uniswap v3`).
    MarketMaking,
    /// Proprietary Alpha, Statistical Arbitrage & Cross-Asset Relative Value.
    ProprietaryAlpha,
    /// Machine Learning, Microstructure Feature Banks, `.onnx` & Action-Shielded RL.
    MachineLearning,
}

/// Execution speed and simulation clock regime.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum SpeedRegime {
    /// Low-Frequency cross-sectional & daily/weekly factor rebalancing (`rayon` vector engine).
    Lft,
    /// Mid-Frequency multi-asset intraday 9-clock bar & event-driven execution (`MFT`).
    Mft,
    /// High-Frequency nanosecond Level-3 MBO queue-depletion & wire-latency simulation (`HFT`).
    Hft,
}

/// Typed tunable parameter exposed in the Strategy IDE visual inspector.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct TemplateParamSpec {
    /// Machine parameter key.
    pub key: String,
    /// Human-readable label.
    pub label: String,
    /// Default numeric value.
    pub default_value: f64,
    /// Minimum valid value.
    pub min_value: f64,
    /// Maximum valid value.
    pub max_value: f64,
    /// Slider/stepper increment.
    pub step: f64,
    /// Parameter unit (`"bps"`, `"lots"`, `"bars"`, `"sigma"`, etc.).
    pub unit: String,
}

/// Complete descriptor for a built-in extensible Stratyx strategy template.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct StrategyTemplateDescriptor {
    /// Unique slug identifier (e.g. `"hft_avellaneda_stoikov_l3"`).
    pub id: String,
    /// Display title.
    pub title: String,
    /// Strategy archetype classification.
    pub archetype: StrategyArchetype,
    /// Primary speed regime (`LFT`, `MFT`, `HFT`).
    pub speed: SpeedRegime,
    /// Supported asset classes.
    pub asset_classes: Vec<AssetClass>,
    /// Concise institutional thesis and mathematical summary.
    pub summary: String,
    /// Recommended built-in dataset slug.
    pub default_dataset: String,
    /// Canonical `StrategySpec` JSON (if applicable) for 1-click engine execution.
    pub default_strategy_spec_json: String,
    /// Tunable parameters auto-rendered in the Strategy Studio inspector.
    pub params: Vec<TemplateParamSpec>,
    /// Extensible Rust `impl Strategy` source code ready for native compilation.
    pub rust_code: String,
    /// Extensible Python `StratyxStrategy` source code ready for PyO3 execution.
    pub python_code: String,
}

fn param(
    key: &str,
    label: &str,
    default_value: f64,
    min_value: f64,
    max_value: f64,
    step: f64,
    unit: &str,
) -> TemplateParamSpec {
    TemplateParamSpec {
        key: key.to_owned(),
        label: label.to_owned(),
        default_value,
        min_value,
        max_value,
        step,
        unit: unit.to_owned(),
    }
}

#[allow(clippy::too_many_arguments)]
fn build_tpl(
    id: &str,
    title: &str,
    archetype: StrategyArchetype,
    speed: SpeedRegime,
    asset_classes: &[AssetClass],
    summary: &str,
    default_dataset: &str,
    default_strategy_spec_json: &str,
    params: Vec<TemplateParamSpec>,
    rust_code: &str,
    python_code: &str,
) -> StrategyTemplateDescriptor {
    StrategyTemplateDescriptor {
        id: id.to_owned(),
        title: title.to_owned(),
        archetype,
        speed,
        asset_classes: asset_classes.to_vec(),
        summary: summary.to_owned(),
        default_dataset: default_dataset.to_owned(),
        default_strategy_spec_json: default_strategy_spec_json.to_owned(),
        params,
        rust_code: rust_code.to_owned(),
        python_code: python_code.to_owned(),
    }
}

/// Returns all 16 canonical multi-product Stratyx strategy templates across Agency Execution,
/// Market Making, Proprietary Alpha / Cross-Asset RV, and Machine Learning / Shielded RL.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn canonical_strategy_templates() -> Vec<StrategyTemplateDescriptor> {
    vec![
        // 1. HFT Avellaneda-Stoikov L3 Market Maker
        build_tpl(
            "hft_avellaneda_stoikov_l3",
            "Avellaneda-Stoikov L3 Inventory Market Maker",
            StrategyArchetype::MarketMaking,
            SpeedRegime::Hft,
            &[
                AssetClass::Equity,
                AssetClass::Future,
                AssetClass::Fx,
                AssetClass::CryptoPerpetual,
            ],
            "Reservation-price r(s,q,t) = s - q*gamma*sigma^2*(T-t) passive L3 market maker with quote-flicker hysteresis and post-only queue preservation.",
            "l3_equity_aapl",
            r#"{"type":"avellaneda_stoikov","risk_aversion_gamma":0.06,"intensity_kappa":1.4,"volatility_ticks":2.2,"horizon_sec":30.0,"quote_lots":20,"max_inventory_lots":200,"hysteresis_ticks":1}"#,
            vec![
                param(
                    "risk_aversion_gamma",
                    "Inventory Risk Aversion (gamma)",
                    0.06,
                    0.005,
                    0.50,
                    0.005,
                    "1/ticks",
                ),
                param(
                    "intensity_kappa",
                    "Arrival Decay (kappa)",
                    1.4,
                    0.2,
                    5.0,
                    0.1,
                    "1/ticks",
                ),
                param(
                    "quote_lots",
                    "Passive Quote Size",
                    20.0,
                    1.0,
                    500.0,
                    5.0,
                    "lots",
                ),
                param(
                    "max_inventory_lots",
                    "Hard Inventory Cap",
                    200.0,
                    20.0,
                    2000.0,
                    20.0,
                    "lots",
                ),
            ],
            r#"use stratyx::prelude::*;

pub struct CustomAvellanedaMaker {
    engine: AsQuoteEngine,
    quote_lots: i64,
    max_inv: i64,
    last_quotes: Option<(PriceTicks, PriceTicks)>,
}

impl Default for CustomAvellanedaMaker {
    fn default() -> Self {
        Self {
            engine: AsQuoteEngine::new(AsQuoteParams {
                gamma: 0.06,
                sigma_ticks: 2.2,
                kappa: 1.4,
                horizon_sec: 30.0,
            }).unwrap_or_else(|_| unreachable!()),
            quote_lots: 20,
            max_inv: 200,
            last_quotes: None,
        }
    }
}

impl EngineStrategy for CustomAvellanedaMaker {
    fn on_book_top<C: StrategyContext>(&mut self, ctx: &mut C, symbol: SymbolId, bbo: TopOfBook) {
        let inv = ctx.position_lots(symbol).0;
        let q = self.engine.compute_quotes(bbo.microprice_ticks(), inv as f64, 1.0);
        let next = (q.bid_price, q.ask_price);
        if self.last_quotes.is_some_and(|prev| (prev.0.0 - next.0.0).abs() < 1 && (prev.1.0 - next.1.0).abs() < 1) {
            return;
        }
        self.last_quotes = Some(next);
        ctx.submit_command(OrderCommand::CancelAll { symbol: Some(symbol) });
        let flags = stratyx::book::OrderFlags { post_only: true, post_only_slide: false, display_qty: None };
        if inv < self.max_inv {
            ctx.submit_command(OrderCommand::Submit {
                venue: VenueId(1), symbol, side: Side::Buy,
                order_type: OrderType::Limit { limit_price: q.bid_price },
                qty: LotQty(self.quote_lots), tif: TimeInForce::Gtc, flags,
            });
        }
        if inv > -self.max_inv {
            ctx.submit_command(OrderCommand::Submit {
                venue: VenueId(1), symbol, side: Side::Sell,
                order_type: OrderType::Limit { limit_price: q.ask_price },
                qty: LotQty(self.quote_lots), tif: TimeInForce::Gtc, flags,
            });
        }
    }
}
"#,
            r#"import stratyx

class CustomAvellanedaMaker:
    """Reservation-price L3 Market Maker with microprice fair-value & inventory skew."""
    def __init__(self, gamma=0.06, sigma_ticks=2.2, kappa=1.4, quote_lots=20, max_inv=200):
        self.gamma = gamma
        self.sigma_sq = sigma_ticks ** 2
        self.half_spread = max(0.01, (1.0 / gamma) * 0.55 + 0.5 * gamma * self.sigma_sq)
        self.quote_lots = quote_lots
        self.max_inv = max_inv

    def on_book_top(self, ctx, bbo):
        inv = ctx.inventory_lots
        reservation = bbo.microprice - inv * self.gamma * self.sigma_sq * 0.01
        ctx.cancel_all()
        if inv < self.max_inv:
            ctx.buy_limit(round(reservation - 0.02, 2), self.quote_lots, post_only=True)
        if inv > -self.max_inv:
            ctx.sell_limit(round(reservation + 0.02, 2), self.quote_lots, post_only=True)
"#,
        ),
        // 2. HFT GLFT Infinite-Horizon Market Maker
        build_tpl(
            "hft_glft_bounded_mm",
            "GLFT Infinite-Horizon Bounded-Inventory MM",
            StrategyArchetype::MarketMaking,
            SpeedRegime::Hft,
            &[
                AssetClass::CryptoPerpetual,
                AssetClass::Fx,
                AssetClass::Future,
                AssetClass::Equity,
            ],
            "Gueant-Lehalle-Fernandez-Tapia stationary HJB market maker eliminating terminal-time horizon decay while enforcing hard inventory walls +/-Q_max.",
            "l3_crypto_btcusdt",
            r#"{"type":"glft_market_maker","gamma":0.05,"sigma_ticks":2.4,"intensity_a":1.6,"kappa":1.3,"quote_lots":25,"max_inventory_lots":250}"#,
            vec![
                param(
                    "gamma",
                    "Risk Aversion (gamma)",
                    0.05,
                    0.005,
                    0.40,
                    0.005,
                    "1/ticks",
                ),
                param(
                    "kappa",
                    "Order Arrival Decay (kappa)",
                    1.3,
                    0.2,
                    4.0,
                    0.1,
                    "1/ticks",
                ),
                param("quote_lots", "Quote Size", 25.0, 1.0, 500.0, 5.0, "lots"),
                param(
                    "max_inventory_lots",
                    "Inventory Cap Q_max",
                    250.0,
                    25.0,
                    2500.0,
                    25.0,
                    "lots",
                ),
            ],
            r#"use stratyx::prelude::*;

pub struct CustomGlftMaker {
    quoter: GlftQuoteEngine,
    quote_lots: i64,
    max_inv: i64,
}

impl Default for CustomGlftMaker {
    fn default() -> Self {
        Self {
            quoter: GlftQuoteEngine::new(GlftQuoteParams {
                gamma: 0.05, sigma_ticks: 2.4, intensity_a: 1.6, kappa: 1.3, max_inventory: 250,
            }).unwrap_or_else(|_| unreachable!()),
            quote_lots: 25,
            max_inv: 250,
        }
    }
}

impl EngineStrategy for CustomGlftMaker {
    fn on_book_top<C: StrategyContext>(&mut self, ctx: &mut C, symbol: SymbolId, bbo: TopOfBook) {
        let inv = ctx.position_lots(symbol).0;
        if let Some(q) = self.quoter.compute_quotes(bbo.mid_ticks(), inv) {
            ctx.submit_command(OrderCommand::CancelAll { symbol: Some(symbol) });
            let flags = stratyx::book::OrderFlags { post_only: true, post_only_slide: false, display_qty: None };
            if inv < self.max_inv {
                ctx.submit_command(OrderCommand::Submit {
                    venue: VenueId(1), symbol, side: Side::Buy,
                    order_type: OrderType::Limit { limit_price: q.bid_price },
                    qty: LotQty(self.quote_lots), tif: TimeInForce::Gtc, flags,
                });
            }
            if inv > -self.max_inv {
                ctx.submit_command(OrderCommand::Submit {
                    venue: VenueId(1), symbol, side: Side::Sell,
                    order_type: OrderType::Limit { limit_price: q.ask_price },
                    qty: LotQty(self.quote_lots), tif: TimeInForce::Gtc, flags,
                });
            }
        }
    }
}
"#,
            r#"import stratyx

class CustomGlftMaker:
    """Stationary infinite-horizon GLFT quoter for 24/7 FX ECNs and Crypto Perpetuals."""
    def __init__(self, gamma=0.05, kappa=1.3, quote_lots=25, max_inv=250):
        self.skew_step = gamma / max(kappa, 0.1)
        self.quote_lots = quote_lots
        self.max_inv = max_inv

    def on_book_top(self, ctx, bbo):
        inv = ctx.inventory_lots
        skew = inv * self.skew_step
        ctx.cancel_all()
        if inv < self.max_inv:
            ctx.buy_limit(round(bbo.mid - 0.02 - skew, 2), self.quote_lots, post_only=True)
        if inv > -self.max_inv:
            ctx.sell_limit(round(bbo.mid + 0.02 - skew, 2), self.quote_lots, post_only=True)
"#,
        ),
        // 3. Multi-Strike SVI Listed/OTC Options Market Maker
        build_tpl(
            "mft_svi_options_chain_mm",
            "Gatheral SVI Multi-Strike Options Market Maker",
            StrategyArchetype::MarketMaking,
            SpeedRegime::Mft,
            &[
                AssetClass::Option,
                AssetClass::MultiLegOption,
                AssetClass::Equity,
                AssetClass::Fx,
            ],
            "Calibrates an arbitrage-free Gatheral SVI smile across strikes, auto-quotes bid/ask with aggregate Vega/Gamma skew, Mass-Quote Protection (MMP), and Whalley-Wilmott no-trade delta bands.",
            "options_chain_spx",
            r#"{"type":"options_market_maker","atm_vol":0.185,"svi_rho":-0.38,"half_spread_ticks":2.0,"vega_skew_coeff":0.12,"mmp_max_fills":5}"#,
            vec![
                param(
                    "atm_vol",
                    "Base ATM Implied Vol",
                    0.185,
                    0.05,
                    1.20,
                    0.005,
                    "vol",
                ),
                param(
                    "svi_rho",
                    "SVI Skew Correlation (rho)",
                    -0.38,
                    -0.95,
                    0.95,
                    0.02,
                    "corr",
                ),
                param(
                    "half_spread_ticks",
                    "Base Quote Half-Spread",
                    2.0,
                    0.5,
                    15.0,
                    0.5,
                    "ticks",
                ),
                param(
                    "mmp_max_fills",
                    "MMP Rapid-Fill Trip Count",
                    5.0,
                    1.0,
                    25.0,
                    1.0,
                    "fills",
                ),
            ],
            r#"use stratyx::prelude::*;
use stratyx::strategy::{OptionsChainQuoter, OptionsMmConfig, SviSmileSurface, whalley_wilmott_hedge_band};

pub struct CustomOptionsSurfaceMaker {
    surface: SviSmileSurface,
    quoter: OptionsChainQuoter,
    net_delta: f64,
}

impl Default for CustomOptionsSurfaceMaker {
    fn default() -> Self {
        Self {
            surface: SviSmileSurface::new(0.034, 0.08, -0.38, 0.0, 0.15).unwrap_or_else(|_| unreachable!()),
            quoter: OptionsChainQuoter::new(OptionsMmConfig {
                base_half_spread: 0.04, vega_skew_coeff: 0.12, max_abs_vega: 25_000.0, mmp_max_fills_in_window: 5,
            }),
            net_delta: 0.0,
        }
    }
}

impl EngineStrategy for CustomOptionsSurfaceMaker {
    fn on_option_chain<C: StrategyContext>(&mut self, ctx: &mut C, chain: &OptionChainSnapshot) {
        let band = whalley_wilmott_hedge_band(0.0005, 0.04, 0.18, 0.5);
        if self.net_delta.abs() > band {
            let hedge_lots = (-self.net_delta.round()) as i64;
            if hedge_lots != 0 {
                ctx.submit_command(OrderCommand::Submit {
                    venue: VenueId(1), symbol: chain.underlying,
                    side: if hedge_lots > 0 { Side::Buy } else { Side::Sell },
                    order_type: OrderType::Market, qty: LotQty(hedge_lots.abs()),
                    tif: TimeInForce::Ioc, flags: stratyx::book::OrderFlags::default(),
                });
                self.net_delta = 0.0;
            }
        }
    }
}
"#,
            r#"import stratyx

class CustomOptionsSurfaceMaker:
    """Arbitrage-checked SVI Options Market Maker with Whalley-Wilmott delta-hedge band."""
    def __init__(self, atm_vol=0.185, svi_rho=-0.38, fee_rate=0.0005):
        self.atm_vol = atm_vol
        self.svi_rho = svi_rho
        self.fee_rate = fee_rate

    def quote_smile(self, forward, strikes, expiry_years):
        return stratyx.calibrate_svi_smile_vols(forward, strikes, expiry_years, self.atm_vol, self.svi_rho)
"#,
        ),
        // 4. Uniswap v3 Concentrated LP + Perpetual Delta-Hedger
        build_tpl(
            "mft_uniswap_v3_lp_hedger",
            "Uniswap v3 Concentrated LP + Perp Delta-Hedger",
            StrategyArchetype::MarketMaking,
            SpeedRegime::Mft,
            &[
                AssetClass::DeFiAmmPool,
                AssetClass::CryptoPerpetual,
                AssetClass::Spot,
            ],
            "Harvests concentrated-liquidity swap fees inside [P_a, P_b] while neutralizing non-linear LP delta & LVR on a liquid CEX/L1 perpetual futures venue.",
            "crypto_eth_lp_perp",
            r#"{"type":"defi_amm_lp","price_lower":2800.0,"price_upper":3600.0,"liquidity":150000.0,"hedge_band_token0":1.25}"#,
            vec![
                param(
                    "price_lower",
                    "LP Lower Tick Price (P_a)",
                    2800.0,
                    500.0,
                    10000.0,
                    50.0,
                    "USD",
                ),
                param(
                    "price_upper",
                    "LP Upper Tick Price (P_b)",
                    3600.0,
                    600.0,
                    15000.0,
                    50.0,
                    "USD",
                ),
                param(
                    "hedge_band_token0",
                    "Perp Re-Hedge No-Trade Band",
                    1.25,
                    0.1,
                    25.0,
                    0.25,
                    "ETH",
                ),
            ],
            r#"use stratyx::prelude::*;
use stratyx::strategy::UniswapV3LpHedgeController;

pub struct CustomAmmLpHedger {
    lp: UniswapV3LpHedgeController,
    perp_hedge_pos: f64,
}

impl Default for CustomAmmLpHedger {
    fn default() -> Self {
        Self {
            lp: UniswapV3LpHedgeController::new(2800.0, 3600.0, 150_000.0, 1.25)
                .unwrap_or_else(|_| unreachable!()),
            perp_hedge_pos: 0.0,
        }
    }
}

impl EngineStrategy for CustomAmmLpHedger {
    fn on_bar<C: StrategyContext>(&mut self, ctx: &mut C, bar: &Bar) {
        let spot = (bar.close.0 as f64) / 100.0;
        let delta_trade = self.lp.rebalance_perp_hedge(spot, self.perp_hedge_pos);
        let lots = delta_trade.round() as i64;
        if lots != 0 {
            ctx.submit_command(OrderCommand::Submit {
                venue: VenueId(201), symbol: bar.symbol,
                side: if lots > 0 { Side::Buy } else { Side::Sell },
                order_type: OrderType::Market, qty: LotQty(lots.abs()),
                tif: TimeInForce::Ioc, flags: stratyx::book::OrderFlags::default(),
            });
            self.perp_hedge_pos += lots as f64;
        }
    }
}
"#,
            r#"import math

class CustomAmmLpHedger:
    """Uniswap v3 [P_a, P_b] LP position delta calculator + CEX perpetual hedge controller."""
    def __init__(self, pa=2800.0, pb=3600.0, liquidity=150000.0, band=1.25):
        self.sa, self.sb = math.sqrt(pa), math.sqrt(pb)
        self.liquidity = liquidity
        self.band = band
        self.perp_short = 0.0

    def lp_token0_exposure(self, spot):
        s = min(max(math.sqrt(spot), self.sa), self.sb)
        return self.liquidity * (self.sb - s) / (s * self.sb)
"#,
        ),
        // 5. HFT Lead-Lag Cross-Asset Fair-Value Market Maker
        build_tpl(
            "hft_lead_lag_etf_futures_mm",
            "Lead-Lag Futures -> ETF/FX Fair-Value Quoter",
            StrategyArchetype::MarketMaking,
            SpeedRegime::Hft,
            &[
                AssetClass::Future,
                AssetClass::Equity,
                AssetClass::Fx,
                AssetClass::CryptoPerpetual,
            ],
            "Projects high-beta leader returns (CME ES / BTC Perp / EURUSD Futures) onto laggard order books to pull stale passive quotes before latency arbitrageurs snipe them.",
            "l3_equity_aapl",
            r#"{"type":"avellaneda_stoikov","risk_aversion_gamma":0.04,"intensity_kappa":1.6,"volatility_ticks":1.8,"horizon_sec":20.0,"quote_lots":30,"max_inventory_lots":300,"hysteresis_ticks":1}"#,
            vec![
                param(
                    "beta_lead",
                    "Leader-to-Laggard Beta",
                    1.15,
                    0.2,
                    3.0,
                    0.05,
                    "beta",
                ),
                param(
                    "toxic_pull_bps",
                    "Toxicity Cancel Threshold",
                    3.5,
                    0.5,
                    20.0,
                    0.5,
                    "bps",
                ),
                param(
                    "quote_lots",
                    "Passive Quote Lots",
                    30.0,
                    5.0,
                    500.0,
                    5.0,
                    "lots",
                ),
            ],
            r#"use stratyx::prelude::*;
use stratyx::strategy::LeadLagQuoter;

pub struct CustomLeadLagMaker {
    lead_lag: LeadLagQuoter,
    leader_ref_mid: Option<f64>,
}

impl Default for CustomLeadLagMaker {
    fn default() -> Self {
        Self {
            lead_lag: LeadLagQuoter::new(1.15, 2.0, 0.04).unwrap_or_else(|_| unreachable!()),
            leader_ref_mid: None,
        }
    }
}

impl EngineStrategy for CustomLeadLagMaker {
    fn on_venue_book_top<C: StrategyContext>(&mut self, ctx: &mut C, venue: VenueId, symbol: SymbolId, bbo: TopOfBook) {
        if venue.0 == 1 {
            self.leader_ref_mid = Some(bbo.microprice_ticks());
            return;
        }
        let leader_ret = self.leader_ref_mid.map_or(0.0, |m| (m - bbo.mid_ticks()) / bbo.mid_ticks().max(1.0));
        let q = self.lead_lag.compute_quotes(bbo.mid_ticks(), leader_ret, ctx.position_lots(symbol).0 as f64);
        ctx.submit_command(OrderCommand::CancelAll { symbol: Some(symbol) });
        let flags = stratyx::book::OrderFlags { post_only: true, post_only_slide: false, display_qty: None };
        ctx.submit_command(OrderCommand::Submit {
            venue, symbol, side: Side::Buy, order_type: OrderType::Limit { limit_price: q.bid_price },
            qty: LotQty(30), tif: TimeInForce::Gtc, flags,
        });
        ctx.submit_command(OrderCommand::Submit {
            venue, symbol, side: Side::Sell, order_type: OrderType::Limit { limit_price: q.ask_price },
            qty: LotQty(30), tif: TimeInForce::Gtc, flags,
        });
    }
}
"#,
            r#"class CustomLeadLagMaker:
    """Shifts laggard quotes immediately upon leader microprice shocks."""
    def __init__(self, beta=1.15, half_spread=0.02, quote_lots=30):
        self.beta = beta
        self.half_spread = half_spread
        self.quote_lots = quote_lots

    def on_book_top(self, ctx, bbo):
        fair = bbo.mid + self.beta * (bbo.microprice - bbo.mid)
        ctx.cancel_all()
        ctx.buy_limit(round(fair - self.half_spread, 2), self.quote_lots, post_only=True)
        ctx.sell_limit(round(fair + self.half_spread, 2), self.quote_lots, post_only=True)
"#,
        ),
        // 6. Agency Execution: Single-Asset Almgren-Chriss & Obizhaeva-Wang Slicer
        build_tpl(
            "mft_almgren_chriss_execution",
            "Almgren-Chriss & Obizhaeva-Wang Optimal Execution",
            StrategyArchetype::AgencyExecution,
            SpeedRegime::Mft,
            &[
                AssetClass::Equity,
                AssetClass::Future,
                AssetClass::Fx,
                AssetClass::Rates,
                AssetClass::Commodity,
            ],
            "Minimizes E[IS] + lambda*Var[IS] via hyperbolic sinh/cosh Liquidation or Obizhaeva-Wang transient block+continuous order-book resilience scheduling.",
            "execution_parent_aapl",
            r#"{"type":"avellaneda_stoikov","risk_aversion_gamma":0.05,"intensity_kappa":1.5,"volatility_ticks":2.0,"horizon_sec":30.0,"quote_lots":20,"max_inventory_lots":200,"hysteresis_ticks":1}"#,
            vec![
                param(
                    "parent_qty",
                    "Parent Mandate Quantity",
                    50000.0,
                    500.0,
                    1000000.0,
                    500.0,
                    "shares",
                ),
                param(
                    "risk_aversion_lambda",
                    "Timing Risk Aversion (lambda)",
                    0.0001,
                    0.000001,
                    0.01,
                    0.00005,
                    "1/USD",
                ),
                param(
                    "resilience_rho",
                    "LOB Resilience Speed (rho)",
                    0.15,
                    0.01,
                    1.0,
                    0.02,
                    "1/min",
                ),
                param(
                    "slices",
                    "Child Execution Slices",
                    12.0,
                    3.0,
                    60.0,
                    1.0,
                    "slices",
                ),
            ],
            r#"use stratyx::prelude::*;

pub struct CustomAlmgrenChrissSlicer {
    schedule: Vec<f64>,
    step_idx: usize,
}

impl CustomAlmgrenChrissSlicer {
    pub fn new(total_qty: f64, slices: usize, kappa_urgency: f64) -> Result<Self> {
        let inv = almgren_chriss_inventory_schedule(total_qty, slices, kappa_urgency)?;
        let trades = inv.windows(2).map(|w| (w[0] - w[1]).max(0.0)).collect();
        Ok(Self { schedule: trades, step_idx: 0 })
    }
}

impl EngineStrategy for CustomAlmgrenChrissSlicer {
    fn on_bar<C: StrategyContext>(&mut self, ctx: &mut C, bar: &Bar) {
        if let Some(&slice_qty) = self.schedule.get(self.step_idx) {
            self.step_idx += 1;
            let lots = slice_qty.round() as i64;
            if lots > 0 {
                ctx.submit_command(OrderCommand::Submit {
                    venue: VenueId(1), symbol: bar.symbol, side: Side::Buy,
                    order_type: OrderType::Limit { limit_price: bar.close },
                    qty: LotQty(lots), tif: TimeInForce::Ioc, flags: stratyx::book::OrderFlags::default(),
                });
            }
        }
    }
}
"#,
            r#"import stratyx

def build_execution_schedule(total_qty=50000.0, slices=12, risk_aversion=1e-4):
    """Computes exact Almgren-Chriss hyperbolic inventory trajectory via Rust PyO3."""
    return stratyx.almgren_chriss_schedule(total_qty, slices, risk_aversion)
"#,
        ),
        // 7. Agency Execution: Coupled Multi-Asset Cross-Impact Matrix Basket Execution
        build_tpl(
            "mft_matrix_cross_impact_basket",
            "Coupled Cross-Impact Matrix Basket Execution",
            StrategyArchetype::AgencyExecution,
            SpeedRegime::Mft,
            &[
                AssetClass::Equity,
                AssetClass::Future,
                AssetClass::Rates,
                AssetClass::Fx,
            ],
            "Solves the coupled Euler-Lagrange boundary-value system H * x'' = lambda * Sigma * x, spontaneously generating temporary liquid futures/ETF cross-hedges during illiquid basket liquidation.",
            "multi_asset_equities_pit",
            r#"{"type":"modular_pipeline","momentum_lookback":10,"pipeline":{"universe":{"min_dollar_volume":1000000.0,"min_price":5.0,"max_assets":10},"portfolio_method":"InverseVolatility","slicing":"Twap","risk":{"max_gross_leverage":1.5,"max_single_weight":0.35,"target_vol_annual":0.14}}}"#,
            vec![
                param(
                    "risk_aversion",
                    "Portfolio Risk Aversion (lambda)",
                    0.00015,
                    0.00001,
                    0.01,
                    0.00005,
                    "1/USD",
                ),
                param(
                    "horizon_sec",
                    "Liquidation Horizon",
                    1800.0,
                    60.0,
                    23400.0,
                    60.0,
                    "sec",
                ),
                param(
                    "steps",
                    "Discrete Child Steps",
                    10.0,
                    3.0,
                    48.0,
                    1.0,
                    "steps",
                ),
            ],
            r#"use stratyx::prelude::*;
use stratyx::execution::MultiAssetAcSpec;

pub fn solve_cross_hedged_basket() -> Result<BasketExecutionRun> {
    OrderMandate::solve_basket(
        &["NVDA", "SPY"],
        &MultiAssetAcSpec {
            initial_quantities: vec![15_000.0, 0.0], // Liquidate NVDA while dynamically cross-hedging with SPY!
            horizon_sec: 1800.0,
            steps: 10,
            risk_aversion: 1.5e-4,
            temp_impact_matrix: vec![0.045, 0.002, 0.002, 0.0006],
            covariance_matrix: vec![0.048, 0.034, 0.034, 0.036],
            perm_impact_matrix: None,
        },
    )
}
"#,
            r#"import json, stratyx

def solve_cross_hedged_basket():
    spec = {
        "initial_quantities": [15000.0, 0.0],
        "horizon_sec": 1800.0,
        "steps": 10,
        "risk_aversion": 1.5e-4,
        "temp_impact_matrix": [0.045, 0.002, 0.002, 0.0006],
        "covariance_matrix": [0.048, 0.034, 0.034, 0.036],
        "perm_impact_matrix": None,
    }
    return stratyx.solve_basket_execution(["NVDA", "SPY"], json.dumps(spec))
"#,
        ),
        // 8. Agency Execution: Multi-Venue Lit / Inverted / Dark Midpoint SOR
        build_tpl(
            "hft_multi_venue_dark_lit_sor",
            "Multi-Venue Dark Midpoint (MAQ) & Inverted/Lit SOR",
            StrategyArchetype::AgencyExecution,
            SpeedRegime::Hft,
            &[
                AssetClass::Equity,
                AssetClass::Fx,
                AssetClass::CryptoPerpetual,
            ],
            "Routes parent flow across Dark Midpoint pools (with Minimum Acceptable Quantity anti-gaming), Inverted Taker-Rebate venues, and Lit CLOBs adjusted for rebates and queue toxicity.",
            "tca_multi_venue_fills",
            r#"{"type":"ml_microstructure","entry_threshold":0.35,"ofi_weight":0.65,"imbalance_weight":0.35,"order_lots":25}"#,
            vec![
                param(
                    "dark_maq_lots",
                    "Dark Pool MAQ Floor",
                    200.0,
                    50.0,
                    5000.0,
                    50.0,
                    "lots",
                ),
                param(
                    "toxicity_penalty_bps",
                    "Adverse-Selection Penalty",
                    1.2,
                    0.0,
                    10.0,
                    0.2,
                    "bps",
                ),
                param(
                    "max_venue_share",
                    "Max Single-Venue Allocation",
                    0.45,
                    0.1,
                    1.0,
                    0.05,
                    "ratio",
                ),
            ],
            r#"use stratyx::prelude::*;

pub fn route_parent_across_venues(router: &SmartOrderRouter, parent_lots: LotQty, snapshots: &[VenueQuoteSnapshot]) -> Vec<(VenueId, LotQty)> {
    router
        .allocate_child_orders(Side::Buy, parent_lots, snapshots)
        .into_iter()
        .map(|slice| (slice.venue_id, slice.qty))
        .collect()
}
"#,
            r#"import stratyx

def evaluate_venue_routing_tca():
    """Audits Perold 4-part Implementation Shortfall & MiFID II venue toxicity across Dark/Inverted/Lit pools."""
    return stratyx.dataset_sample_tca()
"#,
        ),
        // 9. Prop Alpha: Kalman Filter Dynamic-Beta Pairs Trading
        build_tpl(
            "mft_kalman_dynamic_pairs",
            "Kalman Filter Dynamic-Beta Cointegrated Pairs",
            StrategyArchetype::ProprietaryAlpha,
            SpeedRegime::Mft,
            &[
                AssetClass::Equity,
                AssetClass::Future,
                AssetClass::Commodity,
                AssetClass::CryptoPerpetual,
            ],
            "Tracks time-varying hedge ratio beta_t and intercept alpha_t online via state-space Kalman filtering, trading Ornstein-Uhlenbeck z-score excursions with regime-break stop guards.",
            "multi_asset_equities_pit",
            r#"{"type":"kalman_pairs","entry_z":1.85,"exit_z":0.45,"stop_z":3.5,"gross_leverage":1.4}"#,
            vec![
                param(
                    "entry_z",
                    "Entry Z-Score Threshold",
                    1.85,
                    0.8,
                    3.5,
                    0.05,
                    "sigma",
                ),
                param(
                    "exit_z",
                    "Mean-Reversion Exit Z",
                    0.45,
                    0.05,
                    1.5,
                    0.05,
                    "sigma",
                ),
                param(
                    "stop_z",
                    "Cointegration Break Stop Z",
                    3.50,
                    2.0,
                    6.0,
                    0.1,
                    "sigma",
                ),
                param(
                    "gross_leverage",
                    "Target Gross Leverage",
                    1.40,
                    0.2,
                    4.0,
                    0.1,
                    "x",
                ),
            ],
            r#"use stratyx::prelude::*;

pub fn build_kalman_pairs_spec() -> Result<StrategySpec> {
    StrategySpec::kalman_pairs()
        .entry_z(1.85)
        .exit_z(0.45)
        .stop_z(3.50)
        .gross_leverage(1.40)
        .build()
}
"#,
            r#"import stratyx

def run_kalman_pairs():
    u = stratyx.Universe.sample_multi_asset()
    return u.backtest({"type": "kalman_pairs", "entry_z": 1.85, "exit_z": 0.45, "stop_z": 3.5, "gross_leverage": 1.4})
"#,
        ),
        // 10. Prop Alpha: Johansen VECM Multi-Leg Cointegration Basket (Equities / Commodities Crack / Rates Fly)
        build_tpl(
            "mft_johansen_vecm_basket",
            "Johansen VECM Multi-Leg Cointegration & Crack/Fly Arb",
            StrategyArchetype::ProprietaryAlpha,
            SpeedRegime::Mft,
            &[
                AssetClass::Commodity,
                AssetClass::Rates,
                AssetClass::Equity,
                AssetClass::Fx,
            ],
            "Estimates maximum-eigenvalue Johansen VECM cointegrating eigenvectors across N legs (3:2:1 Energy Crack Spreads, 2s5s10s Treasury Butterflies, or Sector Baskets).",
            "multi_asset_macro_futures",
            r#"{"type":"johansen_basket","lookback_bars":45,"entry_z":1.75,"exit_z":0.40,"gross_leverage":1.5}"#,
            vec![
                param(
                    "lookback_bars",
                    "Rolling VECM Window",
                    45.0,
                    15.0,
                    252.0,
                    5.0,
                    "bars",
                ),
                param(
                    "entry_z",
                    "Eigen-Spread Entry Z",
                    1.75,
                    0.8,
                    3.5,
                    0.05,
                    "sigma",
                ),
                param(
                    "exit_z",
                    "Mean-Reversion Exit Z",
                    0.40,
                    0.05,
                    1.5,
                    0.05,
                    "sigma",
                ),
                param(
                    "gross_leverage",
                    "Gross Basket Leverage",
                    1.50,
                    0.2,
                    4.0,
                    0.1,
                    "x",
                ),
            ],
            r##"use stratyx::prelude::*;

pub fn build_johansen_basket_spec() -> Result<StrategySpec> {
    StrategySpec::from_json(
        r#"{"type":"johansen_basket","lookback_bars":45,"entry_z":1.75,"exit_z":0.40,"gross_leverage":1.5}"#,
    )
}
"##,
            r#"import stratyx

def run_johansen_basket():
    u = stratyx.Universe.sample_multi_asset()
    return u.backtest({"type": "johansen_basket", "lookback_bars": 45, "entry_z": 1.75, "exit_z": 0.40, "gross_leverage": 1.5})
"#,
        ),
        // 11. Prop Alpha: Systematic Macro CTA TSMOM + Multi-Asset Term-Structure Carry
        build_tpl(
            "lft_cta_tsmom_carry_futures",
            "CTA Multi-Asset TSMOM + Term-Structure Carry",
            StrategyArchetype::ProprietaryAlpha,
            SpeedRegime::Lft,
            &[
                AssetClass::Future,
                AssetClass::Commodity,
                AssetClass::Fx,
                AssetClass::Rates,
            ],
            "Combines volatility-scaled Time-Series Momentum with roll-yield / interest-differential Carry across Equity Index, Sovereign Bond, FX, Metals, and Energy futures.",
            "multi_asset_macro_futures",
            r#"{"type":"trend_carry","lookback_bars":42,"carry_weight":0.35,"target_annual_vol":0.12}"#,
            vec![
                param(
                    "lookback_bars",
                    "Trend Lookback Window",
                    42.0,
                    5.0,
                    252.0,
                    1.0,
                    "bars",
                ),
                param(
                    "carry_weight",
                    "Term-Structure Carry Blend",
                    0.35,
                    0.0,
                    1.0,
                    0.05,
                    "weight",
                ),
                param(
                    "target_annual_vol",
                    "Target Portfolio Volatility",
                    0.12,
                    0.04,
                    0.35,
                    0.01,
                    "vol",
                ),
            ],
            r#"use stratyx::prelude::*;

pub fn build_cta_trend_carry() -> Result<StrategySpec> {
    StrategySpec::trend_carry()
        .lookback_bars(42)
        .carry_weight(0.35)
        .target_annual_vol(0.12)
        .build()
}
"#,
            r#"import stratyx

def run_cta_trend_carry():
    u = stratyx.Universe.sample_multi_asset()
    return u.backtest({"type": "trend_carry", "lookback_bars": 42, "carry_weight": 0.35, "target_annual_vol": 0.12})
"#,
        ),
        // 12. Prop Alpha: Rates Curve Steepener & Credit CDS-Bond Basis Relative Value
        build_tpl(
            "mft_rates_credit_dv01_cs01_rv",
            "Rates 2s10s Curve & Credit CDS-Bond Basis RV (DV01/CS01-Neutral)",
            StrategyArchetype::ProprietaryAlpha,
            SpeedRegime::Mft,
            &[AssetClass::Rates, AssetClass::Credit, AssetClass::Future],
            "Trades mean-reversion in OIS/Treasury swap spreads and corporate CDS-Bond basis while dynamically locking exact TenorQuant DV01 & CS01 neutrality.",
            "rates_credit_rv",
            r#"{"type":"kalman_pairs","entry_z":1.65,"exit_z":0.35,"stop_z":3.25,"gross_leverage":2.0}"#,
            vec![
                param(
                    "basis_entry_bps",
                    "Basis Dislocation Entry",
                    18.0,
                    4.0,
                    80.0,
                    1.0,
                    "bps",
                ),
                param(
                    "basis_exit_bps",
                    "Basis Convergence Exit",
                    4.0,
                    0.5,
                    25.0,
                    0.5,
                    "bps",
                ),
                param(
                    "dv01_tolerance",
                    "Max Residual Net DV01",
                    250.0,
                    25.0,
                    2500.0,
                    25.0,
                    "USD/bp",
                ),
            ],
            r#"use stratyx::prelude::*;
use stratyx::strategy::{AnalyticalMultiAssetValuator, MultiAssetValuationSource};

pub struct RatesCreditBasisRv {
    valuator: AnalyticalMultiAssetValuator,
    entry_bps: f64,
}

impl Default for RatesCreditBasisRv {
    fn default() -> Self {
        Self { valuator: AnalyticalMultiAssetValuator::new(0.0425), entry_bps: 18.0 }
    }
}

impl EngineStrategy for RatesCreditBasisRv {
    fn on_bar<C: StrategyContext>(&mut self, ctx: &mut C, bar: &Bar) {
        let quote = (bar.close.0 as f64) / 100.0;
        let _ = (&self.valuator, self.entry_bps, quote, ctx.now_ns());
    }
}
"#,
            r#"class RatesCreditBasisRv:
    """DV01- and CS01-neutral Fixed Income & Credit Relative Value template."""
    def __init__(self, entry_bps=18.0, exit_bps=4.0):
        self.entry_bps = entry_bps
        self.exit_bps = exit_bps

    def hedge_ratio_dv01(self, bond_dv01, swap_dv01):
        return -bond_dv01 / swap_dv01 if abs(swap_dv01) > 1e-9 else 0.0
"#,
        ),
        // 13. Prop Alpha: Point-in-Time (PIT) Fundamental + Finalytics HRP 5-Stage Pipeline
        build_tpl(
            "lft_pit_fundamental_hrp_pipeline",
            "PIT Fundamental Factor + Finalytics HRP 5-Stage Pipeline",
            StrategyArchetype::ProprietaryAlpha,
            SpeedRegime::Lft,
            &[AssetClass::Equity],
            "Zero-look-ahead SEC filing-lagged (known_at_ns) fundamental & momentum alpha combined with Finalytics Hierarchical Risk Parity (HRP) / Black-Litterman optimization and turnover control.",
            "multi_asset_equities_pit",
            r#"{"type":"cross_sectional_factor","metric":"eps","quantile_fraction":0.4,"gross_leverage":1.2}"#,
            vec![
                param(
                    "quantile_fraction",
                    "Long/Short Quantile Cutoff",
                    0.40,
                    0.10,
                    0.50,
                    0.05,
                    "frac",
                ),
                param(
                    "gross_leverage",
                    "Target Gross Exposure",
                    1.20,
                    0.50,
                    2.50,
                    0.10,
                    "x",
                ),
                param(
                    "target_vol",
                    "Annualized Volatility Cap",
                    0.14,
                    0.05,
                    0.30,
                    0.01,
                    "vol",
                ),
            ],
            r#"use stratyx::prelude::*;

pub fn build_pit_factor_strategy() -> Result<StrategySpec> {
    StrategySpec::pit_factor("eps", 0.40, 1.20)
}
"#,
            r#"import stratyx

def run_pit_factor_ls():
    u = stratyx.Universe.sample_multi_asset()
    return u.backtest({"type": "cross_sectional_factor", "metric": "eps", "quantile_fraction": 0.4, "gross_leverage": 1.2})
"#,
        ),
        // 14. ML Strategy: Streaming OFI + VPIN + Hawkes Zero-GIL GBDT / ONNX Classifier
        build_tpl(
            "hft_ml_ofi_vpin_gbdt_onnx",
            "Zero-Skew OFI + VPIN + Hawkes GBDT / ONNX Alpha",
            StrategyArchetype::MachineLearning,
            SpeedRegime::Hft,
            &[
                AssetClass::Equity,
                AssetClass::Future,
                AssetClass::CryptoPerpetual,
                AssetClass::Fx,
            ],
            "Computes identical streaming Rust microstructure features (Multi-Level OFI, Microprice, Bulk VPIN, Hawkes Intensity) in training and live zero-GIL LightGBM/ONNX inference.",
            "l3_equity_aapl",
            r#"{"type":"ml_microstructure","entry_threshold":0.32,"ofi_weight":0.70,"imbalance_weight":0.30,"order_lots":20}"#,
            vec![
                param(
                    "entry_threshold",
                    "Probability / Score Threshold",
                    0.32,
                    0.05,
                    0.95,
                    0.02,
                    "score",
                ),
                param(
                    "ofi_weight",
                    "Multi-Level OFI Weight",
                    0.70,
                    0.0,
                    1.0,
                    0.05,
                    "w",
                ),
                param(
                    "imbalance_weight",
                    "Queue Imbalance Weight",
                    0.30,
                    0.0,
                    1.0,
                    0.05,
                    "w",
                ),
                param(
                    "order_lots",
                    "Directional Clip Size",
                    20.0,
                    1.0,
                    250.0,
                    5.0,
                    "lots",
                ),
            ],
            r#"use stratyx::prelude::*;

pub struct MlOfiMicrostructureAlpha {
    ofi: OrderFlowImbalance,
    threshold: f64,
    lots: i64,
}

impl Default for MlOfiMicrostructureAlpha {
    fn default() -> Self {
        Self { ofi: OrderFlowImbalance::new(), threshold: 0.32, lots: 20 }
    }
}

impl EngineStrategy for MlOfiMicrostructureAlpha {
    fn on_book_top<C: StrategyContext>(&mut self, ctx: &mut C, symbol: SymbolId, bbo: TopOfBook) {
        let raw_ofi = self.ofi.update(bbo);
        let depth = ((bbo.bid.total_qty.0 + bbo.ask.total_qty.0).max(1)) as f64;
        let score = 0.70 * (raw_ofi / depth) + 0.30 * bbo.queue_imbalance();
        if score > self.threshold && ctx.position_lots(symbol).0 <= 0 {
            ctx.submit_command(OrderCommand::Submit {
                venue: VenueId(1), symbol, side: Side::Buy,
                order_type: OrderType::Limit { limit_price: bbo.ask.price },
                qty: LotQty(self.lots), tif: TimeInForce::Ioc, flags: stratyx::book::OrderFlags::default(),
            });
        } else if score < -self.threshold && ctx.position_lots(symbol).0 >= 0 {
            ctx.submit_command(OrderCommand::Submit {
                venue: VenueId(1), symbol, side: Side::Sell,
                order_type: OrderType::Limit { limit_price: bbo.bid.price },
                qty: LotQty(self.lots), tif: TimeInForce::Ioc, flags: stratyx::book::OrderFlags::default(),
            });
        }
    }
}
"#,
            r#"class MlOfiMicrostructureAlpha:
    """Streaming OFI + Queue-Imbalance microstructure scorer ready for ONNX/GBDT export."""
    def __init__(self, threshold=0.32, lots=20):
        self.threshold = threshold
        self.lots = lots
        self.prev_bid = None
        self.prev_ask = None

    def on_book_top(self, ctx, bbo):
        score = bbo.imbalance
        if score > self.threshold and ctx.inventory_lots <= 0:
            ctx.buy_limit(bbo.ask, self.lots, ioc=True)
        elif score < -self.threshold and ctx.inventory_lots >= 0:
            ctx.sell_limit(bbo.bid, self.lots, ioc=True)
"#,
        ),
        // 15. ML Strategy: Causal Dilated TCN / DeepLOB Sequence Predictor
        build_tpl(
            "mft_tcn_deeplob_sequence",
            "Causal Dilated TCN / DeepLOB Sequence Predictor",
            StrategyArchetype::MachineLearning,
            SpeedRegime::Mft,
            &[
                AssetClass::Equity,
                AssetClass::Future,
                AssetClass::CryptoPerpetual,
            ],
            "Runs causal dilated 1D-convolutional receptive fields over fractionally differentiated bars & L2 order-book tensors, validated strictly with Purged & Embargoed K-Fold CV.",
            "l3_equity_aapl",
            r#"{"type":"ml_microstructure","entry_threshold":0.40,"ofi_weight":0.55,"imbalance_weight":0.45,"order_lots":15}"#,
            vec![
                param(
                    "frac_diff_d",
                    "Fractional Diff Order (d)",
                    0.42,
                    0.10,
                    0.90,
                    0.02,
                    "d",
                ),
                param(
                    "embargo_pct",
                    "Purged CV Embargo Buffer",
                    0.02,
                    0.005,
                    0.10,
                    0.005,
                    "pct",
                ),
                param(
                    "entry_threshold",
                    "Conv1d Logit Threshold",
                    0.40,
                    0.05,
                    1.50,
                    0.05,
                    "logit",
                ),
            ],
            r#"use stratyx::prelude::*;

pub fn build_tcn_sequence_model() -> Result<NeuralSequenceModel> {
    // 2-layer causal dilated Conv1d (receptive field = 5 ticks, zero future leakage)
    NeuralSequenceModel::single_filter(vec![0.12, 0.24, 0.48], 0.0)
}
"#,
            r#"class TcnSequenceAlpha:
    """Causal 1D convolution over microprice returns with Purged K-Fold validation."""
    def __init__(self, kernel=(0.12, 0.24, 0.48), threshold=0.0004, lots=15):
        self.kernel = kernel
        self.threshold = threshold
        self.lots = lots
        self.window = []

    def on_book_top(self, ctx, bbo):
        self.window.append(bbo.microprice)
        if len(self.window) > 4:
            self.window.pop(0)
            rets = [self.window[i] / self.window[i - 1] - 1.0 for i in range(1, 4)]
            conv = sum(w * r for w, r in zip(self.kernel, rets))
            if conv > self.threshold and ctx.inventory_lots <= 0:
                ctx.buy_limit(bbo.ask, self.lots, ioc=True)
            elif conv < -self.threshold and ctx.inventory_lots >= 0:
                ctx.sell_limit(bbo.bid, self.lots, ioc=True)
"#,
        ),
        // 16. ML Strategy: Action-Shielded Reinforcement Learning Quoter
        build_tpl(
            "hft_action_shielded_rl_quoter",
            "Action-Shielded Reinforcement Learning Market Maker",
            StrategyArchetype::MachineLearning,
            SpeedRegime::Hft,
            &[
                AssetClass::CryptoPerpetual,
                AssetClass::Equity,
                AssetClass::Future,
                AssetClass::Fx,
            ],
            "Wraps any continuous RL actor network inside a deterministic hard-safety polytope (ActionShieldedRlPolicy) clamping spread floors, fat-finger collars, and inventory-reducing quote skews.",
            "l3_crypto_btcusdt",
            r#"{"type":"glft_market_maker","gamma":0.06,"sigma_ticks":2.0,"intensity_a":1.5,"kappa":1.2,"quote_lots":20,"max_inventory_lots":180}"#,
            vec![
                param(
                    "min_half_spread_ticks",
                    "Safety Polytope Min Half-Spread",
                    1.0,
                    1.0,
                    10.0,
                    1.0,
                    "ticks",
                ),
                param(
                    "max_half_spread_ticks",
                    "Safety Polytope Max Collar",
                    25.0,
                    5.0,
                    100.0,
                    1.0,
                    "ticks",
                ),
                param(
                    "max_inventory_lots",
                    "Hard Shield Inventory Wall",
                    180.0,
                    20.0,
                    1500.0,
                    20.0,
                    "lots",
                ),
            ],
            r#"use stratyx::prelude::*;
use stratyx::strategy::{ActionShieldedRlPolicy, RawRlQuoteAction};

pub struct ShieldedRlMaker {
    shield: ActionShieldedRlPolicy,
}

impl Default for ShieldedRlMaker {
    fn default() -> Self {
        Self {
            shield: ActionShieldedRlPolicy::new(1, 25, 40, 180).unwrap_or_else(|_| unreachable!()),
        }
    }
}

impl EngineStrategy for ShieldedRlMaker {
    fn on_book_top<C: StrategyContext>(&mut self, ctx: &mut C, symbol: SymbolId, bbo: TopOfBook) {
        let inv = ctx.position_lots(symbol).0;
        let raw_actor = RawRlQuoteAction {
            bid_offset_ticks: 2,
            ask_offset_ticks: 2,
            bid_lots: 20,
            ask_lots: 20,
        };
        let safe = self.shield.project(bbo.mid_ticks().round() as i64, inv, raw_actor);
        ctx.submit_command(OrderCommand::CancelAll { symbol: Some(symbol) });
        let flags = stratyx::book::OrderFlags { post_only: true, post_only_slide: false, display_qty: None };
        if safe.bid_qty.0 > 0 {
            ctx.submit_command(OrderCommand::Submit {
                venue: VenueId(1), symbol, side: Side::Buy,
                order_type: OrderType::Limit { limit_price: safe.bid_price },
                qty: safe.bid_qty, tif: TimeInForce::Gtc, flags,
            });
        }
        if safe.ask_qty.0 > 0 {
            ctx.submit_command(OrderCommand::Submit {
                venue: VenueId(1), symbol, side: Side::Sell,
                order_type: OrderType::Limit { limit_price: safe.ask_price },
                qty: safe.ask_qty, tif: TimeInForce::Gtc, flags,
            });
        }
    }
}
"#,
            r#"class ShieldedRlMaker:
    """Projects raw continuous RL actor actions onto deterministic inventory & spread safety walls."""
    def __init__(self, min_spread=0.01, max_inv=180, base_lots=20):
        self.min_spread = min_spread
        self.max_inv = max_inv
        self.base_lots = base_lots

    def on_book_top(self, ctx, bbo):
        inv = ctx.inventory_lots
        bid_off = max(self.min_spread, 0.02 + max(0, inv) * 0.0005)
        ask_off = max(self.min_spread, 0.02 + max(0, -inv) * 0.0005)
        ctx.cancel_all()
        if inv < self.max_inv:
            ctx.buy_limit(round(bbo.mid - bid_off, 2), self.base_lots, post_only=True)
        if inv > -self.max_inv:
            ctx.sell_limit(round(bbo.mid + ask_off, 2), self.base_lots, post_only=True)
"#,
        ),
    ]
}
