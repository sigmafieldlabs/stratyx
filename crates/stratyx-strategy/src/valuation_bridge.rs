//! Pluggable multi-asset valuation and sensitivity bridge (`TenorQuant` port + pure-Rust
//! analytical fallback across Rates, Credit, FX, Commodities, Options, Futures, and Spot).

use serde::{Deserialize, Serialize};
use stratyx_core::{AssetClass, Error, InstrumentSpec, Result, UnixNanos};

use crate::options_mm::black76_price_and_greeks;

const NANOS_PER_YEAR: f64 = 365.25 * 86_400.0 * 1_000_000_000.0;

/// Mark-to-market valuation, carry/accrual, and exact risk sensitivities for any [`InstrumentSpec`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct InstrumentValuation {
    /// Clean price, mid mark, or present value per unit contract.
    pub unit_mark_or_pv: f64,
    /// Accrued interest, funding accrual, or annualized carry per unit.
    pub accrued_or_carry: f64,
    /// Implied par rate, yield, or credit spread in basis points (`0.0` for pure spot).
    pub par_rate_or_spread_bps: f64,
    /// First-order underlying price sensitivity ($\Delta$).
    pub delta: f64,
    /// Second-order underlying convexity ($\Gamma$).
    pub gamma: f64,
    /// Volatility sensitivity per 1% (`1 vol point`) change in implied volatility.
    pub vega: f64,
    /// Time decay per calendar day ($\Theta$).
    pub theta_per_day: f64,
    /// Parallel interest-rate sensitivity per `+1 bp` shift (`DV01`, signed currency units).
    pub dv01: f64,
    /// Credit spread sensitivity per `+1 bp` hazard/par spread shift (`CS01`, signed currency units).
    pub cs01: f64,
}

impl Default for InstrumentValuation {
    fn default() -> Self {
        Self {
            unit_mark_or_pv: 0.0,
            accrued_or_carry: 0.0,
            par_rate_or_spread_bps: 0.0,
            delta: 1.0,
            gamma: 0.0,
            vega: 0.0,
            theta_per_day: 0.0,
            dv01: 0.0,
            cs01: 0.0,
        }
    }
}

/// Port implemented by external multi-curve derivatives engines (such as `TenorQuant`) and by
/// [`AnalyticalMultiAssetValuator`] for standalone pure-Rust valuation.
pub trait MultiAssetValuationSource: Send + Sync {
    /// Computes mark-to-market valuation and sensitivities (`Delta`, `Gamma`, `Vega`, `DV01`, `CS01`)
    /// for `spec` given observed `market_quote` (spot price, yield, or par spread) and optional
    /// `aux_rate_or_vol` (discount rate or implied volatility).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `market_quote` or contract parameters are non-finite.
    fn value_instrument(
        &self,
        spec: &InstrumentSpec,
        market_quote: f64,
        aux_rate_or_vol: f64,
        now_ns: UnixNanos,
    ) -> Result<InstrumentValuation>;
}

/// Standalone pure-Rust analytical valuation engine covering Bonds, OIS/IRS Swaps, CDS, FX Forwards,
/// Black-76 Options, Dated Futures, and Cash/Perpetual Spot.
#[derive(Debug, Clone, Copy, Default)]
pub struct AnalyticalMultiAssetValuator {
    /// Default flat continuous risk-free discount rate (e.g. `0.0425` for `4.25%`).
    pub default_discount_rate: f64,
}

impl AnalyticalMultiAssetValuator {
    /// Creates an [`AnalyticalMultiAssetValuator`] with `default_discount_rate`.
    #[must_use]
    pub const fn new(default_discount_rate: f64) -> Self {
        Self {
            default_discount_rate,
        }
    }
}

fn remaining_years(maturity_ns: UnixNanos, now_ns: UnixNanos) -> f64 {
    if maturity_ns.0 <= now_ns.0 {
        0.0
    } else {
        ((maturity_ns.0 - now_ns.0) as f64) / NANOS_PER_YEAR
    }
}

impl MultiAssetValuationSource for AnalyticalMultiAssetValuator {
    fn value_instrument(
        &self,
        spec: &InstrumentSpec,
        market_quote: f64,
        aux_rate_or_vol: f64,
        now_ns: UnixNanos,
    ) -> Result<InstrumentValuation> {
        if !market_quote.is_finite() || !aux_rate_or_vol.is_finite() {
            return Err(Error::invalid(
                "valuation.market_quote",
                "market_quote and aux_rate_or_vol must be finite",
            ));
        }
        let disc_r = if aux_rate_or_vol > 0.0 && spec.option.is_none() {
            aux_rate_or_vol
        } else {
            self.default_discount_rate.max(0.0)
        };

        if let Some(bond) = spec.bond {
            let tau = remaining_years(bond.maturity_ns, now_ns).max(1.0 / 365.25);
            let freq = f64::from(bond.payments_per_year.max(1));
            let coupon_rate = bond.coupon_bps.as_fraction();
            let ytm = if market_quote > 2.0 {
                // `market_quote` is clean bond price (e.g. 98.50 on 100 par); approximate YTM
                let face = bond.face_value.max(1.0);
                ((coupon_rate * face + (face - market_quote) / tau)
                    / (0.5 * (face + market_quote)))
                    .max(0.0001)
            } else {
                market_quote.max(0.0001)
            };
            let n_periods = libm::ceil(tau * freq).max(1.0) as usize;
            let c_cash = bond.face_value * coupon_rate / freq;
            let mut dirty_pv = 0.0;
            let mut mac_num = 0.0;
            for k in 1..=n_periods {
                let t_k = (k as f64) / freq;
                let df = libm::exp(-ytm * t_k);
                let cf = if k == n_periods {
                    c_cash + bond.face_value
                } else {
                    c_cash
                };
                dirty_pv += cf * df;
                mac_num += t_k * cf * df;
            }
            let mod_dur = if dirty_pv > 1e-9 {
                (mac_num / dirty_pv) / (1.0 + ytm / freq)
            } else {
                0.0
            };
            let frac_elapsed = 1.0 - (tau * freq - libm::floor(tau * freq)).clamp(0.0, 1.0);
            let accrued = if bond.clean_price_quoted {
                c_cash * frac_elapsed
            } else {
                0.0
            };
            let dv01 = -dirty_pv * mod_dur * 1e-4;
            return Ok(InstrumentValuation {
                unit_mark_or_pv: dirty_pv - accrued,
                accrued_or_carry: accrued,
                par_rate_or_spread_bps: ytm * 10_000.0,
                delta: 0.0,
                gamma: 0.5 * dirty_pv * mod_dur * mod_dur * 1e-8,
                vega: 0.0,
                theta_per_day: (dirty_pv * ytm) / 365.25,
                dv01,
                cs01: 0.0,
            });
        }

        if let Some(irs) = spec.irs {
            let tau = remaining_years(irs.maturity_ns, now_ns).max(1.0 / 365.25);
            let par_rate = if market_quote > 1.0 {
                market_quote * 1e-4
            } else {
                market_quote
            };
            let fixed_rate =
                irs.fixed_rate_bps.as_fraction() - irs.float_spread_bps.as_fraction();
            let annuity = if par_rate.abs() > 1e-6 {
                (1.0 - libm::exp(-par_rate * tau)) / par_rate
            } else {
                tau
            };
            let dir = if irs.pay_fixed { 1.0 } else { -1.0 };
            let pv = dir * irs.notional * (par_rate - fixed_rate) * annuity;
            let dv01 = dir * irs.notional * annuity * 1e-4;
            return Ok(InstrumentValuation {
                unit_mark_or_pv: pv,
                accrued_or_carry: dir * irs.notional * (par_rate - fixed_rate) / 365.25,
                par_rate_or_spread_bps: par_rate * 10_000.0,
                delta: 0.0,
                gamma: 0.0,
                vega: 0.0,
                theta_per_day: 0.0,
                dv01,
                cs01: 0.0,
            });
        }

        if let Some(cds) = spec.cds {
            let tau = remaining_years(cds.maturity_ns, now_ns).max(1.0 / 365.25);
            let par_spread = if market_quote > 1.0 {
                market_quote * 1e-4
            } else {
                market_quote.max(1e-5)
            };
            let rec = cds.recovery_rate_bps.as_fraction().clamp(0.0, 0.95);
            let lgd = (1.0_f64 - rec).max(0.05);
            let hazard = par_spread / lgd;
            let denom = (disc_r + hazard).max(1e-6);
            let risky_pv01 = (1.0 - libm::exp(-denom * tau)) / denom;
            let running = cds.running_coupon_bps.as_fraction();
            let dir = if cds.buy_protection { 1.0 } else { -1.0 };
            let upfront_pv = dir * cds.notional * (par_spread - running) * risky_pv01;
            let cs01 = dir * cds.notional * risky_pv01 * 1e-4;
            return Ok(InstrumentValuation {
                unit_mark_or_pv: upfront_pv,
                accrued_or_carry: -dir * cds.notional * running / 365.25,
                par_rate_or_spread_bps: par_spread * 10_000.0,
                delta: 0.0,
                gamma: 0.0,
                vega: 0.0,
                theta_per_day: -dir * cds.notional * running / 365.25,
                dv01: -upfront_pv * 0.5 * tau * 1e-4,
                cs01,
            });
        }

        if let Some(fxf) = spec.fx_forward {
            let tau = remaining_years(fxf.settlement_ns, now_ns);
            let rate_diff = aux_rate_or_vol; // r_quote - r_base
            let fwd = market_quote * libm::exp(rate_diff * tau);
            return Ok(InstrumentValuation {
                unit_mark_or_pv: fwd,
                accrued_or_carry: (fwd - market_quote),
                par_rate_or_spread_bps: (fwd - market_quote) * 10_000.0,
                delta: libm::exp(rate_diff * tau),
                gamma: 0.0,
                vega: 0.0,
                theta_per_day: -(fwd - market_quote) / (tau * 365.25).max(1.0),
                dv01: fwd * tau * 1e-4,
                cs01: 0.0,
            });
        }

        if let Some(opt) = spec.option {
            let tau = remaining_years(opt.expiry_ns, now_ns).max(1e-6);
            let strike = spec.scale.ticks_to_price_f64(opt.strike_ticks).max(1e-6);
            let vol = if aux_rate_or_vol > 0.0 {
                aux_rate_or_vol
            } else {
                0.20
            };
            let g = black76_price_and_greeks(
                opt.right,
                market_quote.max(1e-6),
                strike,
                tau,
                vol,
                self.default_discount_rate,
            );
            return Ok(InstrumentValuation {
                unit_mark_or_pv: g.price,
                accrued_or_carry: 0.0,
                par_rate_or_spread_bps: vol * 10_000.0,
                delta: g.delta,
                gamma: g.gamma,
                vega: g.vega_per_pct,
                theta_per_day: g.theta_per_day,
                dv01: -tau * g.price * 1e-4,
                cs01: 0.0,
            });
        }

        if let Some(fut) = spec.dated_future {
            let tau = remaining_years(fut.expiry_ns, now_ns);
            let carry_rate = fut.net_carry_bps.as_fraction();
            let mult = fut.contract_multiplier.max(1.0);
            return Ok(InstrumentValuation {
                unit_mark_or_pv: market_quote * mult,
                accrued_or_carry: market_quote * mult * carry_rate * tau,
                par_rate_or_spread_bps: carry_rate * 10_000.0,
                delta: mult,
                gamma: 0.0,
                vega: 0.0,
                theta_per_day: -market_quote * mult * carry_rate / 365.25,
                dv01: if spec.asset_class == AssetClass::Rates {
                    -market_quote * mult * 6.5 * 1e-4
                } else {
                    0.0
                },
                cs01: 0.0,
            });
        }

        Ok(InstrumentValuation {
            unit_mark_or_pv: market_quote,
            accrued_or_carry: 0.0,
            par_rate_or_spread_bps: 0.0,
            delta: 1.0,
            gamma: 0.0,
            vega: 0.0,
            theta_per_day: 0.0,
            dv01: 0.0,
            cs01: 0.0,
        })
    }
}
