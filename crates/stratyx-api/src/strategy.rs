//! Canonical `"type"`-tagged [`StrategySpec`] and fluent builders uniting Rust, Python dicts,
//! TypeScript/WASM objects, and JSON schema validation across market-making, options, DeFi AMM,
//! statistical arbitrage, systematic macro, fundamental PIT factors, and ML microstructure models.

use serde::{Deserialize, Serialize};
use stratyx_core::{Error, Result, ValidationReport};
use stratyx_strategy::ModularStrategyPipeline;

/// Declarative, JSON-schema-backed strategy specification (`"type"`-tagged `snake_case`) consumable
/// by [`crate::Feed::replay`], [`crate::Universe::backtest`], and [`crate::Universe::compare`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum StrategySpec {
    /// Avellaneda–Stoikov (2008) inventory-skewed L3 limit-order-book market maker.
    AvellanedaStoikov {
        /// Inventory risk-aversion $\gamma > 0$.
        risk_aversion_gamma: f64,
        /// Order arrival decay $\kappa > 0$ (`1/ticks`).
        intensity_kappa: f64,
        /// Diffusive volatility $\sigma > 0$ (`ticks / sqrt(s)`).
        volatility_ticks: f64,
        /// Inventory horizon $\tau > 0$ (`seconds`).
        horizon_sec: f64,
        /// Passive quote size in lots (`> 0`).
        quote_lots: i64,
        /// Hard absolute inventory ceiling in lots (`> 0`).
        max_inventory_lots: i64,
        /// Quote-flicker hysteresis floor in ticks (`>= 1`).
        hysteresis_ticks: i64,
    },
    /// Guéant–Lehalle–Fernandez-Tapia (2013) infinite-horizon market maker with hard inventory caps.
    GlftMarketMaker {
        /// Risk-aversion $\gamma > 0$.
        gamma: f64,
        /// Volatility $\sigma > 0$ (`ticks / sqrt(s)`).
        sigma_ticks: f64,
        /// Touch arrival scale $A > 0$.
        intensity_a: f64,
        /// Arrival decay $\kappa > 0$.
        kappa: f64,
        /// Passive quote size in lots (`> 0`).
        quote_lots: i64,
        /// Hard inventory bound $Q_{\max} > 0$.
        max_inventory_lots: i64,
    },
    /// Listed & crypto options surface market maker with SVI vol surface, vega skew, and `MMP`.
    OptionsMarketMaker {
        /// At-the-money implied volatility (`> 0`).
        atm_vol: f64,
        /// SVI correlation skew $\rho \in (-1, 1)$.
        svi_rho: f64,
        /// Base half-spread in ticks (`> 0`).
        half_spread_ticks: f64,
        /// Vega inventory skew coefficient.
        vega_skew_coeff: f64,
        /// Mass-Quote Protection (`MMP`) rapid-fill trip count (`>= 1`).
        mmp_max_fills: u32,
    },
    /// Concentrated-liquidity `Uniswap v3` active LP range + CEX perpetual delta-hedger.
    DefiAmmLp {
        /// Lower active tick price ($P_a > 0$).
        price_lower: f64,
        /// Upper active tick price ($P_b > P_a$).
        price_upper: f64,
        /// Invariant liquidity $L > 0$.
        liquidity: f64,
        /// Delta-hedge no-trade band in base token0 units (`>= 0`).
        hedge_band_token0: f64,
    },
    /// Kalman-filter dynamic-beta cointegrated pairs statistical arbitrage.
    KalmanPairs {
        /// Entry z-score threshold (`> exit_z`).
        entry_z: f64,
        /// Mean-reversion exit z-score threshold (`> 0`).
        exit_z: f64,
        /// Cointegration breakdown stop-loss z-score (`> entry_z`).
        stop_z: f64,
        /// Target gross allocation leverage (`> 0`).
        gross_leverage: f64,
    },
    /// Time-Series Momentum (`TSMOM`) + Carry systematic macro / multi-asset allocator.
    TrendCarry {
        /// Trailing trend lookback window in bars (`>= 2`).
        lookback_bars: usize,
        /// Blending weight on carry vs. trend (`[0.0, 1.0]`).
        carry_weight: f64,
        /// Target annualized portfolio volatility (`> 0`).
        target_annual_vol: f64,
    },
    /// Look-ahead-safe Point-in-Time (`PIT`) fundamental cross-sectional factor long/short portfolio.
    CrossSectionalFactor {
        /// PIT fundamental metric key (e.g. `"eps"`, `"roe"`, `"fcf_yield"`).
        metric: String,
        /// Top/bottom quantile fraction (`(0.0, 0.5]`).
        quantile_fraction: f64,
        /// Target gross leverage (`> 0`).
        gross_leverage: f64,
    },
    /// Online microstructure `OFI` + queue-imbalance linear/ML directional alpha strategy.
    MlMicrostructure {
        /// Signal entry threshold (`> 0`).
        entry_threshold: f64,
        /// Weight on normalized Level-1 `OFI`.
        ofi_weight: f64,
        /// Weight on BBO queue imbalance.
        imbalance_weight: f64,
        /// Order size in lots (`> 0`).
        order_lots: i64,
    },
    /// Johansen (1991) $N$-asset VECM cointegrated basket statistical arbitrage (`U5`).
    JohansenBasket {
        /// Rolling VECM estimation window in bars (`>= 12`).
        lookback_bars: usize,
        /// Spread z-score entry threshold (`> exit_z`).
        entry_z: f64,
        /// Spread z-score mean-reversion exit threshold (`> 0`).
        exit_z: f64,
        /// Target gross basket leverage (`> 0`).
        gross_leverage: f64,
    },
    /// Five-stage institutional modular pipeline (`Universe -> Alpha -> Portfolio -> Execution -> Risk`, `U5`).
    ModularPipeline {
        /// Trailing momentum/alpha horizon in bars (`>= 2`).
        momentum_lookback: usize,
        /// Declarative 5-stage pipeline configuration.
        pipeline: ModularStrategyPipeline,
    },
    /// User-defined row-major (`n_periods × n_assets`) target portfolio weight matrix.
    CustomWeights {
        /// Display name for tearsheets, tournaments, and walk-forward tables.
        name: String,
        /// Flattened row-major `n_periods × n_assets` target portfolio weights.
        weights: Vec<f64>,
    },
}

impl StrategySpec {
    /// Human-readable strategy title for reports and comparison tables.
    #[must_use]
    pub fn display_name(&self) -> String {
        match self {
            Self::AvellanedaStoikov { .. } => String::from("Avellaneda-Stoikov L3 MM"),
            Self::GlftMarketMaker { .. } => String::from("GLFT Infinite-Horizon MM"),
            Self::OptionsMarketMaker { .. } => String::from("SVI Options Chain MM"),
            Self::DefiAmmLp { .. } => String::from("Uniswap v3 LP + Perp Hedger"),
            Self::KalmanPairs { .. } => String::from("Kalman Dynamic-Beta Pairs"),
            Self::TrendCarry { lookback_bars, .. } => {
                format!("TSMOM ({lookback_bars}b) + Carry")
            }
            Self::CrossSectionalFactor { metric, .. } => {
                format!("PIT Factor L/S ({metric})")
            }
            Self::MlMicrostructure { .. } => String::from("ML Microstructure (OFI + QI)"),
            Self::JohansenBasket { lookback_bars, .. } => {
                format!("Johansen VECM Basket ({lookback_bars}b)")
            }
            Self::ModularPipeline {
                momentum_lookback, ..
            } => format!("5-Stage Modular Pipeline ({momentum_lookback}b)"),
            Self::CustomWeights { name, .. } => name.clone(),
        }
    }

    /// Deserializes and validates a [`StrategySpec`] from a `"type"`-tagged JSON string.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if JSON syntax or domain parameters are invalid.
    pub fn from_json(json_str: &str) -> Result<Self> {
        let spec: Self = serde_json::from_str(json_str)
            .map_err(|e| Error::invalid("strategy_spec.json", e.to_string()))?;
        spec.validate()?;
        Ok(spec)
    }

    /// Serializes this [`StrategySpec`] to a canonical JSON string.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if serialization fails.
    pub fn to_json(&self) -> Result<String> {
        serde_json::to_string(self)
            .map_err(|e| Error::invalid("strategy_spec.to_json", e.to_string()))
    }

    /// Validates all parameters simultaneously into a multi-issue [`ValidationReport`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if one or more parameters violate domain bounds.
    pub fn validate(&self) -> Result<()> {
        let mut rep = ValidationReport::new();
        match self {
            Self::AvellanedaStoikov {
                risk_aversion_gamma,
                intensity_kappa,
                volatility_ticks,
                horizon_sec,
                quote_lots,
                max_inventory_lots,
                hysteresis_ticks,
            } => {
                if !(*risk_aversion_gamma > 0.0 && risk_aversion_gamma.is_finite()) {
                    rep.push("avellaneda_stoikov.risk_aversion_gamma", "must be > 0");
                }
                if !(*intensity_kappa > 0.0 && intensity_kappa.is_finite()) {
                    rep.push("avellaneda_stoikov.intensity_kappa", "must be > 0");
                }
                if !(*volatility_ticks > 0.0 && volatility_ticks.is_finite()) {
                    rep.push("avellaneda_stoikov.volatility_ticks", "must be > 0");
                }
                if !(*horizon_sec > 0.0 && horizon_sec.is_finite()) {
                    rep.push("avellaneda_stoikov.horizon_sec", "must be > 0");
                }
                if *quote_lots <= 0 {
                    rep.push("avellaneda_stoikov.quote_lots", "must be > 0");
                }
                if *max_inventory_lots < *quote_lots {
                    rep.push(
                        "avellaneda_stoikov.max_inventory_lots",
                        "must be >= quote_lots",
                    );
                }
                if *hysteresis_ticks < 1 {
                    rep.push("avellaneda_stoikov.hysteresis_ticks", "must be >= 1");
                }
            }
            Self::GlftMarketMaker {
                gamma,
                sigma_ticks,
                intensity_a,
                kappa,
                quote_lots,
                max_inventory_lots,
            } => {
                if !(*gamma > 0.0 && *sigma_ticks > 0.0 && *intensity_a > 0.0 && *kappa > 0.0) {
                    rep.push(
                        "glft_market_maker.params",
                        "gamma, sigma, A, kappa must be > 0",
                    );
                }
                if *quote_lots <= 0 || *max_inventory_lots < *quote_lots {
                    rep.push(
                        "glft_market_maker.lots",
                        "quote_lots > 0 and max_inventory >= quote_lots",
                    );
                }
            }
            Self::OptionsMarketMaker {
                atm_vol,
                svi_rho,
                half_spread_ticks,
                mmp_max_fills,
                ..
            } => {
                if !(*atm_vol > 0.0 && atm_vol.is_finite()) {
                    rep.push("options_mm.atm_vol", "must be > 0");
                }
                if !(*svi_rho > -1.0 && *svi_rho < 1.0) {
                    rep.push("options_mm.svi_rho", "must lie strictly in (-1, 1)");
                }
                if *half_spread_ticks <= 0.0 {
                    rep.push("options_mm.half_spread_ticks", "must be > 0");
                }
                if *mmp_max_fills == 0 {
                    rep.push("options_mm.mmp_max_fills", "must be >= 1");
                }
            }
            Self::DefiAmmLp {
                price_lower,
                price_upper,
                liquidity,
                hedge_band_token0,
            } => {
                if !(*price_lower > 0.0 && *price_upper > *price_lower) {
                    rep.push(
                        "defi_amm_lp.range",
                        "requires 0 < price_lower < price_upper",
                    );
                }
                if *liquidity <= 0.0 {
                    rep.push("defi_amm_lp.liquidity", "must be > 0");
                }
                if *hedge_band_token0 < 0.0 {
                    rep.push("defi_amm_lp.hedge_band_token0", "must be >= 0");
                }
            }
            Self::KalmanPairs {
                entry_z,
                exit_z,
                stop_z,
                gross_leverage,
            } => {
                if !(*exit_z > 0.0 && *entry_z > *exit_z && *stop_z > *entry_z) {
                    rep.push(
                        "kalman_pairs.z_thresholds",
                        "requires 0 < exit_z < entry_z < stop_z",
                    );
                }
                if *gross_leverage <= 0.0 {
                    rep.push("kalman_pairs.gross_leverage", "must be > 0");
                }
            }
            Self::TrendCarry {
                lookback_bars,
                carry_weight,
                target_annual_vol,
            } => {
                if *lookback_bars < 2 {
                    rep.push("trend_carry.lookback_bars", "must be >= 2");
                }
                if !(*carry_weight >= 0.0 && *carry_weight <= 1.0) {
                    rep.push("trend_carry.carry_weight", "must lie in [0.0, 1.0]");
                }
                if *target_annual_vol <= 0.0 {
                    rep.push("trend_carry.target_annual_vol", "must be > 0");
                }
            }
            Self::CrossSectionalFactor {
                metric,
                quantile_fraction,
                gross_leverage,
            } => {
                if metric.trim().is_empty() {
                    rep.push(
                        "cross_sectional_factor.metric",
                        "metric name cannot be empty",
                    );
                }
                if !(*quantile_fraction > 0.0 && *quantile_fraction <= 0.5) {
                    rep.push(
                        "cross_sectional_factor.quantile_fraction",
                        "must lie in (0.0, 0.5]",
                    );
                }
                if *gross_leverage <= 0.0 {
                    rep.push("cross_sectional_factor.gross_leverage", "must be > 0");
                }
            }
            Self::MlMicrostructure {
                entry_threshold,
                order_lots,
                ..
            } => {
                if *entry_threshold <= 0.0 {
                    rep.push("ml_microstructure.entry_threshold", "must be > 0");
                }
                if *order_lots <= 0 {
                    rep.push("ml_microstructure.order_lots", "must be > 0");
                }
            }
            Self::JohansenBasket {
                lookback_bars,
                entry_z,
                exit_z,
                gross_leverage,
            } => {
                if *lookback_bars < 12 {
                    rep.push("johansen_basket.lookback_bars", "must be >= 12");
                }
                if !(*exit_z > 0.0 && *entry_z > *exit_z) {
                    rep.push(
                        "johansen_basket.thresholds",
                        "requires 0 < exit_z < entry_z",
                    );
                }
                if *gross_leverage <= 0.0 {
                    rep.push("johansen_basket.gross_leverage", "must be > 0");
                }
            }
            Self::ModularPipeline {
                momentum_lookback, ..
            } => {
                if *momentum_lookback < 2 {
                    rep.push("modular_pipeline.momentum_lookback", "must be >= 2");
                }
            }
            Self::CustomWeights { name, weights } => {
                if name.trim().is_empty() {
                    rep.push("custom_weights.name", "strategy name cannot be empty");
                }
                if weights.is_empty() {
                    rep.push("custom_weights.weights", "weights matrix cannot be empty");
                } else if !weights.iter().all(|w| w.is_finite()) {
                    rep.push(
                        "custom_weights.weights",
                        "all portfolio weights must be finite numbers",
                    );
                }
            }
        }
        rep.into_result()
    }

    /// Starts a fluent [`AvellanedaStoikovBuilder`] with institutional defaults.
    #[must_use]
    pub const fn avellaneda_stoikov() -> AvellanedaStoikovBuilder {
        AvellanedaStoikovBuilder {
            risk_aversion_gamma: 0.05,
            intensity_kappa: 1.2,
            volatility_ticks: 2.0,
            horizon_sec: 30.0,
            quote_lots: 25,
            max_inventory_lots: 250,
            hysteresis_ticks: 1,
        }
    }

    /// Starts a fluent [`GlftBuilder`] with institutional defaults.
    #[must_use]
    pub const fn glft() -> GlftBuilder {
        GlftBuilder {
            gamma: 0.05,
            sigma_ticks: 2.0,
            intensity_a: 1.5,
            kappa: 1.2,
            quote_lots: 25,
            max_inventory_lots: 200,
        }
    }

    /// Starts a fluent [`KalmanPairsBuilder`].
    #[must_use]
    pub const fn kalman_pairs() -> KalmanPairsBuilder {
        KalmanPairsBuilder {
            entry_z: 1.75,
            exit_z: 0.35,
            stop_z: 4.0,
            gross_leverage: 1.0,
        }
    }

    /// Starts a fluent [`TrendCarryBuilder`].
    #[must_use]
    pub const fn trend_carry() -> TrendCarryBuilder {
        TrendCarryBuilder {
            lookback_bars: 10,
            carry_weight: 0.25,
            target_annual_vol: 0.12,
        }
    }

    /// Constructs a validated Point-in-Time fundamental cross-sectional factor strategy.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `metric` is empty or bounds are invalid.
    pub fn pit_factor(metric: &str, quantile_fraction: f64, gross_leverage: f64) -> Result<Self> {
        let s = Self::CrossSectionalFactor {
            metric: metric.to_owned(),
            quantile_fraction,
            gross_leverage,
        };
        s.validate()?;
        Ok(s)
    }

    /// Constructs a validated Johansen ($N \ge 2$) VECM cointegrated basket strategy (`U5`).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `lookback_bars < 12` or z-score thresholds are invalid.
    pub fn johansen_basket(
        lookback_bars: usize,
        entry_z: f64,
        exit_z: f64,
        gross_leverage: f64,
    ) -> Result<Self> {
        let s = Self::JohansenBasket {
            lookback_bars,
            entry_z,
            exit_z,
            gross_leverage,
        };
        s.validate()?;
        Ok(s)
    }

    /// Constructs a validated 5-Stage Modular Strategy Pipeline (`U5`).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `momentum_lookback < 2`.
    pub fn modular_pipeline(
        momentum_lookback: usize,
        pipeline: ModularStrategyPipeline,
    ) -> Result<Self> {
        let s = Self::ModularPipeline {
            momentum_lookback,
            pipeline,
        };
        s.validate()?;
        Ok(s)
    }

    /// Constructs a validated custom target-weight matrix strategy (`n_periods × n_assets` row-major).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `name` is empty or `weights` is empty / non-finite.
    pub fn custom_weights(name: &str, weights: Vec<f64>) -> Result<Self> {
        let s = Self::CustomWeights {
            name: name.to_owned(),
            weights,
        };
        s.validate()?;
        Ok(s)
    }
}

/// Fluent builder for [`StrategySpec::AvellanedaStoikov`].
#[derive(Debug, Clone, Copy)]
pub struct AvellanedaStoikovBuilder {
    risk_aversion_gamma: f64,
    intensity_kappa: f64,
    volatility_ticks: f64,
    horizon_sec: f64,
    quote_lots: i64,
    max_inventory_lots: i64,
    hysteresis_ticks: i64,
}

impl AvellanedaStoikovBuilder {
    /// Sets inventory risk aversion $\gamma > 0$.
    #[must_use]
    pub const fn risk_aversion(mut self, gamma: f64) -> Self {
        self.risk_aversion_gamma = gamma;
        self
    }

    /// Sets order arrival decay $\kappa > 0$.
    #[must_use]
    pub const fn order_intensity(mut self, kappa: f64) -> Self {
        self.intensity_kappa = kappa;
        self
    }

    /// Sets diffusive volatility $\sigma > 0$ in ticks per $\sqrt{\text{sec}}$.
    #[must_use]
    pub const fn volatility_ticks(mut self, sigma: f64) -> Self {
        self.volatility_ticks = sigma;
        self
    }

    /// Sets inventory horizon $\tau > 0$ in seconds.
    #[must_use]
    pub const fn horizon_sec(mut self, tau: f64) -> Self {
        self.horizon_sec = tau;
        self
    }

    /// Sets per-side passive quote size in lots.
    #[must_use]
    pub const fn quote_lots(mut self, lots: i64) -> Self {
        self.quote_lots = lots;
        self
    }

    /// Sets maximum absolute inventory cap in lots.
    #[must_use]
    pub const fn max_inventory_lots(mut self, max_lots: i64) -> Self {
        self.max_inventory_lots = max_lots;
        self
    }

    /// Sets quote-flicker hysteresis floor in ticks (`>= 1`).
    #[must_use]
    pub const fn hysteresis_ticks(mut self, ticks: i64) -> Self {
        self.hysteresis_ticks = ticks;
        self
    }

    /// Validates all parameters and builds [`StrategySpec`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if any parameter is out of range.
    pub fn build(self) -> Result<StrategySpec> {
        let spec = StrategySpec::AvellanedaStoikov {
            risk_aversion_gamma: self.risk_aversion_gamma,
            intensity_kappa: self.intensity_kappa,
            volatility_ticks: self.volatility_ticks,
            horizon_sec: self.horizon_sec,
            quote_lots: self.quote_lots,
            max_inventory_lots: self.max_inventory_lots,
            hysteresis_ticks: self.hysteresis_ticks,
        };
        spec.validate()?;
        Ok(spec)
    }
}

/// Fluent builder for [`StrategySpec::GlftMarketMaker`].
#[derive(Debug, Clone, Copy)]
pub struct GlftBuilder {
    gamma: f64,
    sigma_ticks: f64,
    intensity_a: f64,
    kappa: f64,
    quote_lots: i64,
    max_inventory_lots: i64,
}

impl GlftBuilder {
    /// Sets risk aversion $\gamma > 0$.
    #[must_use]
    pub const fn risk_aversion(mut self, gamma: f64) -> Self {
        self.gamma = gamma;
        self
    }

    /// Sets diffusive volatility $\sigma > 0$ (`ticks / sqrt(s)`).
    #[must_use]
    pub const fn sigma_ticks(mut self, sigma: f64) -> Self {
        self.sigma_ticks = sigma;
        self
    }

    /// Sets arrival intensity $(A, \kappa)$.
    #[must_use]
    pub const fn arrival_intensity(mut self, a: f64, kappa: f64) -> Self {
        self.intensity_a = a;
        self.kappa = kappa;
        self
    }

    /// Sets quote size and hard inventory cap `(quote_lots, max_inventory_lots)`.
    #[must_use]
    pub const fn inventory_bounds(mut self, quote_lots: i64, max_inventory_lots: i64) -> Self {
        self.quote_lots = quote_lots;
        self.max_inventory_lots = max_inventory_lots;
        self
    }

    /// Validates and builds [`StrategySpec`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if any parameter is non-positive.
    pub fn build(self) -> Result<StrategySpec> {
        let spec = StrategySpec::GlftMarketMaker {
            gamma: self.gamma,
            sigma_ticks: self.sigma_ticks,
            intensity_a: self.intensity_a,
            kappa: self.kappa,
            quote_lots: self.quote_lots,
            max_inventory_lots: self.max_inventory_lots,
        };
        spec.validate()?;
        Ok(spec)
    }
}

/// Fluent builder for [`StrategySpec::KalmanPairs`].
#[derive(Debug, Clone, Copy)]
pub struct KalmanPairsBuilder {
    entry_z: f64,
    exit_z: f64,
    stop_z: f64,
    gross_leverage: f64,
}

impl KalmanPairsBuilder {
    /// Sets `(entry_z, exit_z, stop_z)` thresholds (`0 < exit_z < entry_z < stop_z`).
    #[must_use]
    pub const fn thresholds(mut self, entry_z: f64, exit_z: f64, stop_z: f64) -> Self {
        self.entry_z = entry_z;
        self.exit_z = exit_z;
        self.stop_z = stop_z;
        self
    }

    /// Sets target gross allocation leverage (`> 0`).
    #[must_use]
    pub const fn gross_leverage(mut self, leverage: f64) -> Self {
        self.gross_leverage = leverage;
        self
    }

    /// Validates and builds [`StrategySpec`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if z-score ordering is invalid.
    pub fn build(self) -> Result<StrategySpec> {
        let spec = StrategySpec::KalmanPairs {
            entry_z: self.entry_z,
            exit_z: self.exit_z,
            stop_z: self.stop_z,
            gross_leverage: self.gross_leverage,
        };
        spec.validate()?;
        Ok(spec)
    }
}

/// Fluent builder for [`StrategySpec::TrendCarry`].
#[derive(Debug, Clone, Copy)]
pub struct TrendCarryBuilder {
    lookback_bars: usize,
    carry_weight: f64,
    target_annual_vol: f64,
}

impl TrendCarryBuilder {
    /// Sets trailing momentum lookback window in bars (`>= 2`).
    #[must_use]
    pub const fn lookback_bars(mut self, bars: usize) -> Self {
        self.lookback_bars = bars;
        self
    }

    /// Sets carry vs. momentum blend weight (`[0.0, 1.0]`).
    #[must_use]
    pub const fn carry_weight(mut self, weight: f64) -> Self {
        self.carry_weight = weight;
        self
    }

    /// Sets annualized target volatility (`> 0`).
    #[must_use]
    pub const fn target_annual_vol(mut self, vol: f64) -> Self {
        self.target_annual_vol = vol;
        self
    }

    /// Validates and builds [`StrategySpec`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if parameters are invalid.
    pub fn build(self) -> Result<StrategySpec> {
        let spec = StrategySpec::TrendCarry {
            lookback_bars: self.lookback_bars,
            carry_weight: self.carry_weight,
            target_annual_vol: self.target_annual_vol,
        };
        spec.validate()?;
        Ok(spec)
    }
}
