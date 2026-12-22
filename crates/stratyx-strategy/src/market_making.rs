//! Avellaneda–Stoikov (2008), infinite-horizon GLFT (2013), quote-flicker hysteresis, lead-lag
//! fair-value quoting, and [`VolSurfaceSource`] trait (`ST01`).

use serde::{Deserialize, Serialize};
use stratyx_core::{Error, OptionRight, PriceTicks, Result, SymbolId, UnixNanos};

/// Two-sided bid/ask quote output snapped to integer [`PriceTicks`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct QuotePair {
    /// Quoted passive bid in ticks.
    pub bid_ticks: PriceTicks,
    /// Quoted passive ask in ticks (`ask_ticks > bid_ticks`).
    pub ask_ticks: PriceTicks,
}

/// Applies quote-flicker hysteresis: retains `prev` bid or ask tick (preserving exchange FIFO queue
/// priority and OTR budget!) unless `desired` moved by at least `min_move_ticks` or would cross.
#[must_use]
pub fn apply_quote_hysteresis(
    prev: Option<QuotePair>,
    desired: QuotePair,
    min_move_ticks: i64,
) -> QuotePair {
    let Some(old) = prev else {
        return desired;
    };
    let h = min_move_ticks.max(1);
    let bid = if (desired.bid_ticks.0 - old.bid_ticks.0).abs() < h {
        old.bid_ticks.0
    } else {
        desired.bid_ticks.0
    };
    let mut ask = if (desired.ask_ticks.0 - old.ask_ticks.0).abs() < h {
        old.ask_ticks.0
    } else {
        desired.ask_ticks.0
    };
    if ask <= bid {
        ask = desired.ask_ticks.0.max(bid + 1);
    }
    QuotePair {
        bid_ticks: PriceTicks(bid),
        ask_ticks: PriceTicks(ask),
    }
}

/// Parameters governing the Avellaneda–Stoikov inventory-skewed market maker.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct AsQuoteParams {
    /// Inventory risk-aversion parameter $\gamma > 0$.
    pub risk_aversion_gamma: f64,
    /// Price volatility $\sigma > 0$ in tick units per $\sqrt{\text{second}}$.
    pub volatility_ticks_per_sqrt_sec: f64,
    /// Order-book liquidity arrival decay $\kappa > 0$ in inverse ticks.
    pub intensity_kappa: f64,
    /// Effective inventory horizon $\tau > 0$ in seconds.
    pub horizon_sec: f64,
    /// Multiplicative spread widener (`>= 1.0`) driven by real-time VPIN / Hawkes toxicity.
    pub toxicity_multiplier: f64,
}

/// Allocation-free Avellaneda–Stoikov two-sided quote calculator.
#[derive(Debug, Clone, Copy)]
pub struct AsQuoteEngine {
    params: AsQuoteParams,
}

impl AsQuoteEngine {
    /// Validates and builds an [`AsQuoteEngine`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if any physical parameter is non-positive or `toxicity < 1.0`.
    pub fn new(params: AsQuoteParams) -> Result<Self> {
        if !(params.risk_aversion_gamma > 0.0
            && params.volatility_ticks_per_sqrt_sec > 0.0
            && params.intensity_kappa > 0.0
            && params.horizon_sec > 0.0
            && params.toxicity_multiplier >= 1.0)
        {
            return Err(Error::invalid(
                "as_quote.params",
                "gamma, sigma, kappa, horizon_sec must be > 0 and toxicity_multiplier >= 1.0",
            ));
        }
        Ok(Self { params })
    }

    /// Computes reservation price $r = s - q \gamma \sigma^2 \tau$ and optimal outward-rounded
    /// bid/ask [`QuotePair`] guaranteeing `ask_ticks > bid_ticks`.
    #[must_use]
    pub fn quote(&self, reference_mid_ticks: f64, inventory_lots: f64) -> QuotePair {
        let g = self.params.risk_aversion_gamma;
        let var_tau = self.params.volatility_ticks_per_sqrt_sec
            * self.params.volatility_ticks_per_sqrt_sec
            * self.params.horizon_sec;
        let reservation = reference_mid_ticks - inventory_lots * g * var_tau;
        let raw_spread = g * var_tau + (2.0 / g) * libm::log(1.0 + g / self.params.intensity_kappa);
        let half_spread = 0.5 * raw_spread * self.params.toxicity_multiplier;

        let bid = libm::floor(reservation - half_spread) as i64;
        let ask = (libm::ceil(reservation + half_spread) as i64).max(bid + 1);
        QuotePair {
            bid_ticks: PriceTicks(bid),
            ask_ticks: PriceTicks(ask),
        }
    }
}

/// Parameters for Guéant–Lehalle–Fernandez-Tapia (2013) infinite-horizon market making with hard
/// inventory bounds $|q| \le Q_{\max}$ (`ST01`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct GlftQuoteParams {
    /// Risk aversion $\gamma > 0$.
    pub gamma: f64,
    /// Volatility $\sigma > 0$ in ticks per $\sqrt{\text{sec}}$.
    pub sigma_ticks: f64,
    /// Arrival intensity scale $A > 0$ (fills per second at touch).
    pub intensity_a: f64,
    /// Arrival exponential decay $\kappa > 0$ in inverse ticks.
    pub kappa: f64,
    /// Hard absolute inventory ceiling (`> 0.0`) disabling accumulating side at boundary.
    pub max_inventory_lots: f64,
}

/// Closed-form asymptotic Guéant–Lehalle–Fernandez-Tapia (`GLFT`) market-making engine:
///
/// $$\delta_{\infty}^b(q) = c_1 + \frac{\Delta}{2}(2q + 1), \qquad \delta_{\infty}^a(q) = c_1 - \frac{\Delta}{2}(2q - 1)$$
/// where $c_1 = \frac{1}{\kappa}\ln\left(1 + \frac{\kappa}{\gamma}\right)$ and
/// $\Delta = \sqrt{\frac{\gamma \sigma^2}{2 A \kappa}\left(1 + \frac{\kappa}{\gamma}\right)^{1 + \kappa/\gamma}}$.
#[derive(Debug, Clone, Copy)]
pub struct GlftQuoteEngine {
    params: GlftQuoteParams,
    c1: f64,
    skew_step: f64,
}

impl GlftQuoteEngine {
    /// Validates parameters and pre-computes stationary GLFT constants `(c1, skew_step)`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if any parameter is non-positive.
    pub fn new(params: GlftQuoteParams) -> Result<Self> {
        if !(params.gamma > 0.0
            && params.sigma_ticks > 0.0
            && params.intensity_a > 0.0
            && params.kappa > 0.0
            && params.max_inventory_lots > 0.0)
        {
            return Err(Error::invalid(
                "glft.params",
                "all GLFT parameters must be > 0",
            ));
        }
        let ratio = params.kappa / params.gamma;
        let c1 = libm::log(1.0 + ratio) / params.kappa;
        let growth = libm::pow(1.0 + ratio, 1.0 + ratio);
        let skew_step = libm::sqrt(
            (params.gamma * params.sigma_ticks * params.sigma_ticks * growth)
                / (2.0 * params.intensity_a * params.kappa),
        );
        Ok(Self {
            params,
            c1,
            skew_step,
        })
    }

    /// Returns `(enable_bid, enable_ask, QuotePair)` enforcing one-sided pullback at $\pm Q_{\max}$.
    #[must_use]
    pub fn quote_with_caps(
        &self,
        mid_ticks: f64,
        inventory_lots: f64,
        toxicity_mult: f64,
    ) -> (bool, bool, QuotePair) {
        let tox = toxicity_mult.max(1.0);
        let delta_bid =
            (self.c1 + 0.5 * self.skew_step * (2.0 * inventory_lots + 1.0)).max(0.5) * tox;
        let delta_ask =
            (self.c1 - 0.5 * self.skew_step * (2.0 * inventory_lots - 1.0)).max(0.5) * tox;
        let bid = libm::floor(mid_ticks - delta_bid) as i64;
        let ask = (libm::ceil(mid_ticks + delta_ask) as i64).max(bid + 1);
        let enable_bid = inventory_lots < self.params.max_inventory_lots;
        let enable_ask = inventory_lots > -self.params.max_inventory_lots;
        (
            enable_bid,
            enable_ask,
            QuotePair {
                bid_ticks: PriceTicks(bid),
                ask_ticks: PriceTicks(ask),
            },
        )
    }
}

/// Cross-venue / Futures-to-ETF Lead-Lag Fair-Value Quoter (`ST01`).
#[derive(Debug, Clone, Copy)]
pub struct LeadLagQuoter {
    beta: f64,
    basis_intercept_ticks: f64,
    half_spread_ticks: f64,
    inv_skew_per_lot: f64,
}

impl LeadLagQuoter {
    /// Creates a [`LeadLagQuoter`] mapping leader mid $F_t$ to follower fair value $\hat{S}_t = \alpha + \beta F_t$.
    #[must_use]
    pub const fn new(
        beta: f64,
        basis_intercept_ticks: f64,
        half_spread_ticks: f64,
        inv_skew_per_lot: f64,
    ) -> Self {
        Self {
            beta,
            basis_intercept_ticks,
            half_spread_ticks,
            inv_skew_per_lot,
        }
    }

    /// Computes skewed follower [`QuotePair`] and required leader hedge delta `-beta * follower_inv`.
    #[must_use]
    pub fn quote_and_hedge(
        &self,
        leader_mid_ticks: f64,
        follower_inv_lots: f64,
    ) -> (QuotePair, f64) {
        let fair = self.basis_intercept_ticks + self.beta * leader_mid_ticks
            - self.inv_skew_per_lot * follower_inv_lots;
        let hs = self.half_spread_ticks.max(0.5);
        let bid = libm::floor(fair - hs) as i64;
        let ask = (libm::ceil(fair + hs) as i64).max(bid + 1);
        let required_leader_hedge = -self.beta * follower_inv_lots;
        (
            QuotePair {
                bid_ticks: PriceTicks(bid),
                ask_ticks: PriceTicks(ask),
            },
            required_leader_hedge,
        )
    }
}

/// Decoupled volatility-surface trait allowing standalone SVI/Black-76 surfaces or zero-copy
/// in-memory `TenorQuant` calibrated SSVI/SABR surfaces inside `SigmaField Trading`.
pub trait VolSurfaceSource {
    /// Returns annualized implied volatility $\sigma_{\text{imp}}(K, T)$ for `(underlying, strike, expiry, right)`.
    fn implied_vol(
        &self,
        underlying: SymbolId,
        strike_ticks: PriceTicks,
        expiry_ns: UnixNanos,
        right: OptionRight,
    ) -> Option<f64>;
}

/// Risk and skew parameters for Multi-Leg Listed & OTC Options Market Making (`ST02`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct OptionsMmConfig {
    /// Implied-vol bid/ask half-spread floor (for example `0.005` = `0.5` vol points).
    pub min_half_spread_vol: f64,
    /// Portfolio vega inventory skew coefficient (vol shift per unit net vega).
    pub vega_skew_coeff: f64,
    /// Near-expiry pin-risk moneyness band (`|S - K|/S < pin_band` widens spread 2x).
    pub pin_risk_moneyness_band: f64,
    /// Whalley–Wilmott underlying delta-hedging no-trade half-band in delta lots.
    pub delta_hedge_band_lots: f64,
    /// Maximum mass-quote cumulative delta fill before triggering Mass-Quote Protection (`MMP`).
    pub mmp_max_delta_burst: f64,
}
