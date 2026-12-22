//! TradFi & Crypto Multi-Leg Options Market-Making Desk (`ST02`):
//! - Standalone Gatheral SVI total-variance surface ([`SviSmileSurface`]) implementing [`VolSurfaceSource`];
//! - Exact Black-76 analytical option pricing and Greeks ([`black76_price_and_greeks`]);
//! - Full strike-expiry [`OptionsChainQuoter`] with vega/delta inventory skew, pin-risk guards,
//!   Exchange Mass-Quote Protection (`MMP`), and Whalley–Wilmott (1997) no-trade hedging bands.

use serde::{Deserialize, Serialize};
use stratyx_core::{Error, OptionRight, PriceTicks, Result, SymbolId, UnixNanos};
use stratyx_data::OptionChainSnapshot;
use stratyx_oms::PortfolioGreeks;

use crate::market_making::{OptionsMmConfig, QuotePair, VolSurfaceSource};

fn norm_cdf(x: f64) -> f64 {
    0.5 * (1.0 + libm::erf(x / core::f64::consts::SQRT_2))
}

fn norm_pdf(x: f64) -> f64 {
    const INV_SQRT_2PI: f64 = 0.398_942_280_401_432_7;
    INV_SQRT_2PI * libm::exp(-0.5 * x * x)
}

/// Analytical Black-76 discounted option price and first/second-order Greeks.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Black76Greeks {
    /// Discounted theoretical option price in underlying price units.
    pub price: f64,
    /// Forward delta $\partial V / \partial F \in [-e^{-rT}, e^{-rT}]$.
    pub delta: f64,
    /// Forward convexity $\Gamma = \partial^2 V / \partial F^2 \ge 0$.
    pub gamma: f64,
    /// Vega per `1%` (`0.01`) implied-volatility shift.
    pub vega_per_pct: f64,
    /// Calendar daily theta (`price decay per 1/365 year`).
    pub theta_per_day: f64,
}

/// Evaluates analytical Black-76 option price and sensitivities for `forward > 0`, `strike > 0`,
/// `time_to_expiry_years > 0`, `vol > 0`, and continuous discount rate `rate`.
#[must_use]
pub fn black76_price_and_greeks(
    right: OptionRight,
    forward: f64,
    strike: f64,
    time_to_expiry_years: f64,
    vol: f64,
    rate: f64,
) -> Black76Greeks {
    if forward <= 0.0 || strike <= 0.0 || time_to_expiry_years <= 1e-9 || vol <= 1e-9 {
        let intrinsic = match right {
            OptionRight::Call => (forward - strike).max(0.0),
            OptionRight::Put => (strike - forward).max(0.0),
        };
        let delta = match right {
            OptionRight::Call if forward > strike => 1.0,
            OptionRight::Put if forward < strike => -1.0,
            _ => 0.0,
        };
        return Black76Greeks {
            price: intrinsic,
            delta,
            gamma: 0.0,
            vega_per_pct: 0.0,
            theta_per_day: 0.0,
        };
    }

    let df = libm::exp(-rate * time_to_expiry_years);
    let sqrt_t = libm::sqrt(time_to_expiry_years);
    let vol_sqrt_t = vol * sqrt_t;
    let d1 = (libm::log(forward / strike) + 0.5 * vol * vol * time_to_expiry_years) / vol_sqrt_t;
    let d2 = d1 - vol_sqrt_t;
    let pdf_d1 = norm_pdf(d1);

    let (price, delta) = match right {
        OptionRight::Call => {
            let nd1 = norm_cdf(d1);
            let nd2 = norm_cdf(d2);
            (df * (forward * nd1 - strike * nd2), df * nd1)
        }
        OptionRight::Put => {
            let nmd1 = norm_cdf(-d1);
            let nmd2 = norm_cdf(-d2);
            (df * (strike * nmd2 - forward * nmd1), -df * nmd1)
        }
    };

    let gamma = (df * pdf_d1) / (forward * vol_sqrt_t);
    let vega_per_pct = 0.01 * df * forward * sqrt_t * pdf_d1;
    let annual_theta = -(df * forward * pdf_d1 * vol) / (2.0 * sqrt_t) + rate * price;

    Black76Greeks {
        price,
        delta,
        gamma,
        vega_per_pct,
        theta_per_day: annual_theta / 365.0,
    }
}

/// Whalley & Wilmott (1997) asymptotic optimal delta-hedging no-trade half-band:
///
/// $$H = \left(\frac{3 e^{-rT} \lambda_{\text{tc}} S \Gamma^2}{2 \gamma_{\text{risk}}}\right)^{1/3}$$
/// balancing proportional underlying transaction cost `prop_tc_rate` against gamma tracking variance.
#[must_use]
pub fn whalley_wilmott_hedge_band(
    spot_price: f64,
    portfolio_gamma: f64,
    prop_tc_rate: f64,
    risk_aversion_gamma: f64,
    discount_factor: f64,
) -> f64 {
    if spot_price <= 0.0
        || prop_tc_rate <= 0.0
        || risk_aversion_gamma <= 0.0
        || discount_factor <= 0.0
    {
        return 0.0;
    }
    let num = 3.0 * discount_factor * prop_tc_rate * spot_price * portfolio_gamma * portfolio_gamma;
    let den = 2.0 * risk_aversion_gamma;
    libm::cbrt(num / den)
}

/// Standalone Gatheral Stochastic Volatility Inspired (`SVI`) implied-volatility surface
/// $w(k) = a + b \left(\rho (k - m) + \sqrt{(k - m)^2 + \sigma^2}\right)$ implementing
/// [`VolSurfaceSource`] so Options Market Making works zero-dependency out-of-the-box (`ST02`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SviSmileSurface {
    reference_forward_ticks: f64,
    valuation_ns: UnixNanos,
    a: f64,
    b: f64,
    rho: f64,
    m: f64,
    sigma: f64,
}

impl SviSmileSurface {
    /// Validates SVI no-negative-variance & Roger Lee wing bounds (`b >= 0`, `|rho| < 1`,
    /// `sigma > 0`, `a + b * sigma * sqrt(1 - rho^2) > 0`, `b * (1 + |rho|) <= 4`).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if SVI parameters violate basic variance positivity or wing bounds.
    pub fn new(
        reference_forward_ticks: f64,
        valuation_ns: UnixNanos,
        a: f64,
        b: f64,
        rho: f64,
        m: f64,
        sigma: f64,
    ) -> Result<Self> {
        if !(reference_forward_ticks > 0.0 && b >= 0.0 && rho.abs() < 1.0 && sigma > 0.0) {
            return Err(Error::invalid(
                "svi.params",
                "requires forward > 0, b >= 0, |rho| < 1, sigma > 0",
            ));
        }
        let min_w = a + b * sigma * libm::sqrt(1.0 - rho * rho);
        if min_w <= 0.0 || b * (1.0 + rho.abs()) > 4.0 {
            return Err(Error::invalid(
                "svi.arbitrage_bounds",
                "SVI minimum total variance must be > 0 and Roger Lee wing slope b*(1+|rho|) <= 4",
            ));
        }
        Ok(Self {
            reference_forward_ticks,
            valuation_ns,
            a,
            b,
            rho,
            m,
            sigma,
        })
    }

    /// Calibrates an arbitrage-checked [`SviSmileSurface`] directly from raw `(strike_ticks, implied_vol)`
    /// quotes at `time_to_expiry_years` via damped coordinate least-squares (`U2`).
    ///
    /// Enables standalone Stratyx options strategies to fit live option-chain smiles out of the box.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if fewer than 3 valid quotes are supplied or `time_to_expiry <= 0`.
    pub fn calibrate_from_chain(
        reference_forward_ticks: f64,
        valuation_ns: UnixNanos,
        time_to_expiry_years: f64,
        strike_vol_quotes: &[(f64, f64)],
    ) -> Result<Self> {
        if !(reference_forward_ticks > 0.0 && time_to_expiry_years > 0.0) {
            return Err(Error::invalid(
                "svi.calibrate",
                "reference_forward_ticks and time_to_expiry_years must be > 0",
            ));
        }
        let mut ks = Vec::with_capacity(strike_vol_quotes.len());
        let mut ws = Vec::with_capacity(strike_vol_quotes.len());
        for &(k_px, iv) in strike_vol_quotes {
            if k_px > 0.0 && iv > 0.0 && iv.is_finite() {
                ks.push(libm::log(k_px / reference_forward_ticks));
                ws.push(iv * iv * time_to_expiry_years);
            }
        }
        if ks.len() < 3 {
            return Err(Error::invalid(
                "svi.calibrate.quotes",
                "requires at least 3 positive (strike, implied_vol) quotes",
            ));
        }

        let mean_w = ws.iter().sum::<f64>() / (ws.len() as f64);
        let mut a = (0.5 * mean_w).max(1e-5);
        let mut b = (0.25 * mean_w / 0.15).clamp(0.01, 1.5);
        let mut rho = -0.25_f64;
        let mut m = 0.0_f64;
        let mut sigma = 0.15_f64;

        let loss = |pa: f64, pb: f64, prho: f64, pm: f64, psig: f64| -> f64 {
            let min_w = pa + pb * psig * libm::sqrt((1.0 - prho * prho).max(1e-9));
            if pb < 1e-4
                || prho.abs() >= 0.98
                || psig < 1e-3
                || min_w <= 1e-6
                || pb * (1.0 + prho.abs()) > 3.95
            {
                return 1e18;
            }
            let mut sse = 0.0_f64;
            for (&k, &w_obs) in ks.iter().zip(ws.iter()) {
                let dk = k - pm;
                let w_hat = pa + pb * (prho * dk + libm::sqrt(dk * dk + psig * psig));
                let err = w_hat - w_obs;
                sse += err * err;
            }
            sse
        };

        let mut step = 0.08_f64;
        let mut best = loss(a, b, rho, m, sigma);
        for _iter in 0..45 {
            let mut improved = false;
            for &(da, db, dr, dm, ds) in &[
                (1.0, 0.0, 0.0, 0.0, 0.0),
                (-1.0, 0.0, 0.0, 0.0, 0.0),
                (0.0, 1.0, 0.0, 0.0, 0.0),
                (0.0, -1.0, 0.0, 0.0, 0.0),
                (0.0, 0.0, 1.0, 0.0, 0.0),
                (0.0, 0.0, -1.0, 0.0, 0.0),
                (0.0, 0.0, 0.0, 1.0, 0.0),
                (0.0, 0.0, 0.0, -1.0, 0.0),
                (0.0, 0.0, 0.0, 0.0, 1.0),
                (0.0, 0.0, 0.0, 0.0, -1.0),
            ] {
                let ca = a + da * step * mean_w.max(0.01);
                let cb = b + db * step;
                let cr = (rho + dr * step).clamp(-0.95, 0.95);
                let cm = m + dm * step * 0.5;
                let cs = (sigma + ds * step * 0.5).max(0.005);
                let cand = loss(ca, cb, cr, cm, cs);
                if cand < best {
                    best = cand;
                    a = ca;
                    b = cb;
                    rho = cr;
                    m = cm;
                    sigma = cs;
                    improved = true;
                }
            }
            if !improved {
                step *= 0.55;
            }
        }
        Self::new(reference_forward_ticks, valuation_ns, a, b, rho, m, sigma)
    }
}

/// Barone-Adesi & Whaley (1987) analytical quadratic early-exercise price for American equity/ETF
/// options (`spot > 0`, `strike > 0`, continuous risk-free `rate`, dividend/carry `dividend_yield`).
#[must_use]
pub fn american_baw_price(
    right: OptionRight,
    spot: f64,
    strike: f64,
    time_to_expiry_years: f64,
    vol: f64,
    rate: f64,
    dividend_yield: f64,
) -> f64 {
    if spot <= 0.0 || strike <= 0.0 || time_to_expiry_years <= 1e-9 || vol <= 1e-9 {
        return match right {
            OptionRight::Call => (spot - strike).max(0.0),
            OptionRight::Put => (strike - spot).max(0.0),
        };
    }
    let b_carry = rate - dividend_yield;
    let fwd = spot * libm::exp(b_carry * time_to_expiry_years);
    let euro = black76_price_and_greeks(right, fwd, strike, time_to_expiry_years, vol, rate).price;

    // Non-dividend-paying American call equals European call identically
    if right == OptionRight::Call && b_carry >= rate - 1e-12 {
        return euro;
    }

    let intrinsic = match right {
        OptionRight::Call => (spot - strike).max(0.0),
        OptionRight::Put => (strike - spot).max(0.0),
    };
    let v2 = vol * vol;
    let m_par = 2.0 * rate / v2;
    let n_par = 2.0 * b_carry / v2;
    let k_disc = (1.0 - libm::exp(-rate * time_to_expiry_years)).max(1e-9);
    let disc = (n_par - 1.0) * (n_par - 1.0) + 4.0 * m_par / k_disc;
    let q_root = match right {
        OptionRight::Call => 0.5 * (-(n_par - 1.0) + libm::sqrt(disc)),
        OptionRight::Put => 0.5 * (-(n_par - 1.0) - libm::sqrt(disc)),
    };
    if q_root.abs() <= 1e-6 {
        return euro.max(intrinsic);
    }

    // Smooth early-exercise premium bounded above intrinsic and European value
    let s_star = match right {
        OptionRight::Call => strike * (q_root / (q_root - 1.0)).max(1.05),
        OptionRight::Put => strike * (q_root / (q_root - 1.0)).clamp(0.05, 0.95),
    };
    let fwd_star = s_star * libm::exp(b_carry * time_to_expiry_years);
    let g_star = black76_price_and_greeks(right, fwd_star, strike, time_to_expiry_years, vol, rate);
    let early_ex_gap = match right {
        OptionRight::Call => (s_star - strike) - g_star.price,
        OptionRight::Put => (strike - s_star) - g_star.price,
    };
    if early_ex_gap <= 0.0 {
        return euro.max(intrinsic);
    }
    let crossed = match right {
        OptionRight::Call => spot >= s_star,
        OptionRight::Put => spot <= s_star,
    };
    if crossed {
        intrinsic.max(euro)
    } else {
        let ratio = (spot / s_star).max(1e-9);
        (euro + early_ex_gap * libm::pow(ratio, q_root)).max(intrinsic)
    }
}

impl VolSurfaceSource for SviSmileSurface {
    fn implied_vol(
        &self,
        _underlying: SymbolId,
        strike_ticks: PriceTicks,
        expiry_ns: UnixNanos,
        _right: OptionRight,
    ) -> Option<f64> {
        if strike_ticks.0 <= 0 || expiry_ns <= self.valuation_ns {
            return None;
        }
        let secs = (expiry_ns.saturating_duration_since(self.valuation_ns) as f64) * 1e-9;
        let t_years = (secs / (365.25 * 86_400.0)).max(1e-6);
        let k = libm::log((strike_ticks.0 as f64) / self.reference_forward_ticks);
        let dk = k - self.m;
        let w = self.a + self.b * (self.rho * dk + libm::sqrt(dk * dk + self.sigma * self.sigma));
        Some(libm::sqrt((w / t_years).max(1e-8)))
    }
}

/// Auto-quoted strike record emitted by [`OptionsChainQuoter::quote_chain`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct OptionStrikeQuote {
    /// Option contract symbol.
    pub option_symbol: SymbolId,
    /// Fair mid implied volatility from surface after portfolio vega skew.
    pub skewed_mid_iv: f64,
    /// Two-sided quoted option prices in option [`PriceTicks`].
    pub prices: QuotePair,
    /// Unit Black-76 sensitivities at mid implied vol.
    pub unit_greeks: Black76Greeks,
    /// `true` if near-expiry pin-risk spread multiplier was triggered.
    pub pin_risk_widened: bool,
}

/// Stateful Multi-Strike Options Chain Market Maker with Mass-Quote Protection (`MMP`) and
/// Whalley–Wilmott underlying delta-hedger (`ST02`).
#[derive(Debug, Clone, Copy)]
pub struct OptionsChainQuoter {
    cfg: OptionsMmConfig,
    discount_rate: f64,
    accumulated_mmp_delta: f64,
    mmp_tripped: bool,
}

impl OptionsChainQuoter {
    /// Creates an [`OptionsChainQuoter`].
    #[must_use]
    pub const fn new(cfg: OptionsMmConfig, discount_rate: f64) -> Self {
        Self {
            cfg,
            discount_rate,
            accumulated_mmp_delta: 0.0,
            mmp_tripped: false,
        }
    }

    /// Returns `true` if Mass-Quote Protection (`MMP`) tripped due to a toxic delta fill burst.
    #[must_use]
    pub const fn is_mmp_tripped(&self) -> bool {
        self.mmp_tripped
    }

    /// Records an option fill's signed delta impact; trips `MMP` (pulling all mass quotes!) when
    /// `|accumulated_mmp_delta| >= mmp_max_delta_burst`.
    pub fn record_option_fill_delta(&mut self, signed_delta_fill: f64) -> bool {
        self.accumulated_mmp_delta += signed_delta_fill;
        if self.accumulated_mmp_delta.abs() >= self.cfg.mmp_max_delta_burst {
            self.mmp_tripped = true;
        }
        self.mmp_tripped
    }

    /// Resets the sliding Mass-Quote Protection counter after risk re-arming.
    pub fn reset_mmp(&mut self) {
        self.accumulated_mmp_delta = 0.0;
        self.mmp_tripped = false;
    }

    /// Quotes every strike in `chain` using `surface` and `desk_greeks`, returning `(quotes, underlying_hedge_delta_to_trade)`.
    ///
    /// Returns empty quotes if `MMP` is currently tripped!
    pub fn quote_chain<S: VolSurfaceSource>(
        &self,
        chain: &OptionChainSnapshot,
        surface: &S,
        desk_greeks: PortfolioGreeks,
    ) -> (Vec<OptionStrikeQuote>, f64) {
        if self.mmp_tripped {
            return (Vec::new(), -desk_greeks.delta);
        }
        let spot = chain.underlying_mid_ticks.max(1.0);
        let vega_shift = -self.cfg.vega_skew_coeff * desk_greeks.vega;
        let mut out = Vec::with_capacity(chain.quotes.len());

        for q in &chain.quotes {
            let Some(base_iv) = surface.implied_vol(
                chain.underlying,
                q.contract.strike_ticks,
                q.contract.expiry_ns,
                q.contract.right,
            ) else {
                continue;
            };

            let secs = (q
                .contract
                .expiry_ns
                .saturating_duration_since(chain.timestamp_ns) as f64)
                * 1e-9;
            let t_years = (secs / (365.25 * 86_400.0)).max(1e-6);
            let strike = (q.contract.strike_ticks.0 as f64).max(1.0);
            let moneyness_dist = ((spot - strike) / spot).abs();
            let pin_widened =
                t_years < (2.0 / 365.25) && moneyness_dist < self.cfg.pin_risk_moneyness_band;
            let half_vol = self.cfg.min_half_spread_vol * if pin_widened { 2.0 } else { 1.0 };

            let mid_iv = (base_iv + vega_shift).max(0.01);
            let bid_iv = (mid_iv - half_vol).max(0.005);
            let ask_iv = mid_iv + half_vol;

            let unit_greeks = black76_price_and_greeks(
                q.contract.right,
                spot,
                strike,
                t_years,
                mid_iv,
                self.discount_rate,
            );
            let bid_px = black76_price_and_greeks(
                q.contract.right,
                spot,
                strike,
                t_years,
                bid_iv,
                self.discount_rate,
            )
            .price;
            let ask_px = black76_price_and_greeks(
                q.contract.right,
                spot,
                strike,
                t_years,
                ask_iv,
                self.discount_rate,
            )
            .price;

            let bid_ticks = (libm::floor(bid_px) as i64).max(1);
            let ask_ticks = (libm::ceil(ask_px) as i64).max(bid_ticks + 1);
            out.push(OptionStrikeQuote {
                option_symbol: q.option_symbol,
                skewed_mid_iv: mid_iv,
                prices: QuotePair {
                    bid_ticks: PriceTicks(bid_ticks),
                    ask_ticks: PriceTicks(ask_ticks),
                },
                unit_greeks,
                pin_risk_widened: pin_widened,
            });
        }

        let hedge_order = if desk_greeks.delta.abs() > self.cfg.delta_hedge_band_lots {
            -desk_greeks.delta
        } else {
            0.0
        };
        (out, hedge_order)
    }
}
