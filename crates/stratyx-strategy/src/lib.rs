//! Unified strategy lifecycle contract (`Backtest = Paper = Live`) and institutional strategy
//! kernels (`P6`: `ST01`–`ST03`):
//! - **CLOB & Multi-Asset Market Making (`ST01`):** Avellaneda–Stoikov, infinite-horizon GLFT with
//!   hard inventory caps, quote-flicker hysteresis, and ETF/futures lead-lag quoting;
//! - **Listed & OTC Options Market Making (`ST02`):** Pluggable [`VolSurfaceSource`] (`TenorQuant`
//!   bridge) + standalone arbitrage-checked SVI & Black-76 surface/Greeks, full chain auto-quoting
//!   with vega/gamma/delta skew, pin-risk guards, Mass-Quote Protection (`MMP`), and
//!   Whalley–Wilmott asymptotic delta-hedging bands;
//! - **Crypto Perp, DeFi AMM, Stat-Arb & Shielded RL (`ST03`):** Perpetual funding/basis quoter,
//!   `Uniswap v3` active LP & CEX delta-hedger, Kalman pairs & TSMOM/carry kernels,
//!   [`PortfolioTargetSource`] (`Finalytics` bridge), and [`ActionShieldedRlPolicy`].
//!
//! Pure Rust and `wasm32-unknown-unknown` compatible.

pub mod crypto_quant;
pub mod market_making;
pub mod options_mm;
pub mod pipeline;
pub mod portfolio_bridge;
pub mod templates;
pub mod traits;
pub mod valuation_bridge;

pub use crypto_quant::{
    ActionShieldedRlPolicy, KalmanPairsSignal, PerpFundingBasisQuoter, RawRlQuoteAction,
    ShieldedQuoteDecision, TsmomCarrySignal, UniswapV3LpHedgeController,
};
pub use market_making::{
    AsQuoteEngine, AsQuoteParams, GlftQuoteEngine, GlftQuoteParams, LeadLagQuoter, OptionsMmConfig,
    QuotePair, VolSurfaceSource, apply_quote_hysteresis,
};
pub use options_mm::{
    Black76Greeks, OptionStrikeQuote, OptionsChainQuoter, SviSmileSurface, american_baw_price,
    black76_price_and_greeks, whalley_wilmott_hedge_band,
};
pub use pipeline::{
    AlphaInsight, ExecutionSlicingRule, ModularStrategyPipeline, PortfolioConstructionMethod,
    RiskOverlayConfig, UniverseCandidate, UniverseFilterConfig,
};
pub use portfolio_bridge::{PortfolioTargetSource, TargetAllocation};
pub use templates::{
    SpeedRegime, StrategyArchetype, StrategyTemplateDescriptor, TemplateParamSpec,
    canonical_strategy_templates,
};
pub use traits::{OrderCommand, Strategy, StrategyContext};
pub use valuation_bridge::{
    AnalyticalMultiAssetValuator, InstrumentValuation, MultiAssetValuationSource,
};
