//! 5-Stage Modular Institutional Strategy Pipeline (`U2`):
//! `UniverseFilter -> AlphaInsight -> PortfolioConstruction -> ExecutionSlicing -> RiskOverlay`.
//!
//! Delivers QuantConnect LEAN's separation of alpha, standalone portfolio construction (with
//! seamless `Finalytics` pluggability), execution slicing, and real-time drawdown/leverage brakes
//! in allocation-minimal pure Rust.

use serde::{Deserialize, Serialize};
use stratyx_core::{Error, Result, SymbolId};

/// Candidate security snapshot evaluated by Stage 1 ([`UniverseFilterConfig`]).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct UniverseCandidate {
    /// Instrument symbol.
    pub symbol: SymbolId,
    /// Latest close or mid price.
    pub price: f64,
    /// Trailing average daily dollar volume (`ADV`).
    pub adv_notional: f64,
    /// Trailing quoted bid-ask spread in basis points.
    pub spread_bps: f64,
    /// Annualized realized asset volatility (`> 0`).
    pub annual_vol: f64,
}

/// Stage 1 — Coarse & fine liquidity/microstructure universe screener.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(default)]
pub struct UniverseFilterConfig {
    /// Minimum share/unit price (`e.g. $5.00` penny-stock exclusion).
    pub min_price: f64,
    /// Minimum trailing average daily dollar volume (`e.g. $10_000_000`).
    pub min_adv_notional: f64,
    /// Maximum bid-ask spread ceiling in basis points.
    pub max_spread_bps: f64,
    /// Maximum count of top-liquidity assets admitted (`>= 1`).
    pub max_constituents: usize,
}

impl Default for UniverseFilterConfig {
    fn default() -> Self {
        Self {
            min_price: 5.0,
            min_adv_notional: 5_000_000.0,
            max_spread_bps: 35.0,
            max_constituents: 100,
        }
    }
}

impl UniverseFilterConfig {
    /// Screens `candidates` by liquidity, price, and spread, returning top-`max_constituents`
    /// symbols ordered by descending `ADV` (tie-broken deterministically by `SymbolId`).
    #[must_use]
    pub fn select(&self, candidates: &[UniverseCandidate]) -> Vec<UniverseCandidate> {
        let mut eligible: Vec<UniverseCandidate> = candidates
            .iter()
            .copied()
            .filter(|c| {
                c.price >= self.min_price
                    && c.adv_notional >= self.min_adv_notional
                    && c.spread_bps <= self.max_spread_bps
                    && c.annual_vol > 0.0
            })
            .collect();
        eligible.sort_by(|a, b| {
            b.adv_notional
                .total_cmp(&a.adv_notional)
                .then_with(|| a.symbol.cmp(&b.symbol))
        });
        eligible.truncate(self.max_constituents.max(1));
        eligible
    }
}

/// Stage 2 — Directional or relative-value alpha forecast with confidence and exponential decay.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct AlphaInsight {
    /// Forecast symbol.
    pub symbol: SymbolId,
    /// Expected return magnitude over forecast horizon (signed: `> 0` bullish, `< 0` bearish).
    pub expected_return: f64,
    /// Statistical confidence weight in `[0.0, 1.0]`.
    pub confidence: f64,
    /// Forecast half-life in bars/periods (`> 0`).
    pub half_life_periods: f64,
}

impl AlphaInsight {
    /// Exponentially decayed confidence-weighted alpha score after `elapsed_periods >= 0`.
    #[must_use]
    pub fn decayed_score(&self, elapsed_periods: f64) -> f64 {
        let hl = self.half_life_periods.max(1e-6);
        let decay = libm::exp(-core::f64::consts::LN_2 * elapsed_periods.max(0.0) / hl);
        self.expected_return * self.confidence.clamp(0.0, 1.0) * decay
    }
}

/// Stage 3 — Standalone Trading-Desk Portfolio Construction rule translating [`AlphaInsight`]s into
/// target portfolio weights.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PortfolioConstructionMethod {
    /// Equal-weight signed allocation across active insights (`sum(|w|) == gross_leverage`).
    EqualWeight {
        /// Target gross exposure (`e.g. 1.0`).
        gross_leverage: f64,
    },
    /// Inverse-volatility risk-parity weighting scaled to `target_annual_vol`.
    InverseVolRiskParity {
        /// Target annualized portfolio volatility (`e.g. 0.12`).
        target_annual_vol: f64,
        /// Per-name absolute weight cap.
        max_weight: f64,
    },
    /// Dollar-neutral confidence/information-ratio weighted long-short book with turnover buffer.
    DollarNeutralIrWeighted {
        /// Gross long + short leverage (`e.g. 2.0` = `100%` long / `100%` short).
        gross_leverage: f64,
        /// Per-name absolute weight cap.
        max_weight: f64,
        /// No-trade turnover band (`|w_new - w_old| < buffer` retains `w_old`).
        turnover_buffer: f64,
    },
}

/// Stage 4 — Child-order slicing policy translating portfolio weight deltas into execution slices.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ExecutionSlicingRule {
    /// Single immediate slice (`100%` on rebalance bar).
    Immediate,
    /// Uniform `N`-slice intraday TWAP child schedule.
    TwapSlices {
        /// Slice count (`>= 1`).
        slices: usize,
    },
    /// Volume-participation cap (`max_pov_rate` of bar `ADV`).
    MaxParticipation {
        /// Participation ceiling in `(0.0, 0.5]`.
        max_pov_rate: f64,
    },
}

/// Stage 5 — Real-time Risk Management Overlay (drawdown brake + concentration/leverage ceilings).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(default)]
pub struct RiskOverlayConfig {
    /// Drawdown fraction (`e.g. 0.08` = `8%`) where linear de-leveraging begins.
    pub drawdown_brake_start: f64,
    /// Hard stop drawdown fraction (`e.g. 0.15` = `15%`) flattening portfolio to `0.0`.
    pub drawdown_hard_stop: f64,
    /// Maximum portfolio gross leverage (`sum(|w_i|)`).
    pub max_gross_leverage: f64,
    /// Maximum single-asset absolute weight (`|w_i|`).
    pub max_single_weight: f64,
}

impl Default for RiskOverlayConfig {
    fn default() -> Self {
        Self {
            drawdown_brake_start: 0.08,
            drawdown_hard_stop: 0.16,
            max_gross_leverage: 2.0,
            max_single_weight: 0.25,
        }
    }
}

/// Complete 5-stage institutional strategy pipeline (`Universe -> Alpha -> Portfolio -> Execution -> Risk`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(default)]
pub struct ModularStrategyPipeline {
    /// Stage 1 universe filter.
    pub universe_filter: UniverseFilterConfig,
    /// Stage 3 portfolio construction model.
    pub construction: PortfolioConstructionMethod,
    /// Stage 4 execution child-slicing policy.
    pub execution: ExecutionSlicingRule,
    /// Stage 5 risk management overlay.
    pub risk_overlay: RiskOverlayConfig,
}

impl Default for ModularStrategyPipeline {
    fn default() -> Self {
        Self {
            universe_filter: UniverseFilterConfig::default(),
            construction: PortfolioConstructionMethod::DollarNeutralIrWeighted {
                gross_leverage: 1.5,
                max_weight: 0.4,
                turnover_buffer: 0.01,
            },
            execution: ExecutionSlicingRule::TwapSlices { slices: 2 },
            risk_overlay: RiskOverlayConfig::default(),
        }
    }
}

impl ModularStrategyPipeline {
    /// Validates pipeline configuration.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if drawdown thresholds or leverage caps are invalid.
    pub fn validate(&self) -> Result<()> {
        if !(0.0 < self.risk_overlay.drawdown_brake_start
            && self.risk_overlay.drawdown_brake_start < self.risk_overlay.drawdown_hard_stop
            && self.risk_overlay.max_gross_leverage > 0.0
            && self.risk_overlay.max_single_weight > 0.0)
        {
            return Err(Error::invalid(
                "pipeline.risk_overlay",
                "requires 0 < drawdown_brake_start < drawdown_hard_stop and positive leverage caps",
            ));
        }
        Ok(())
    }

    /// Executes Stages 1 through 5 for a rebalance step, returning `(symbol, target_weight, first_child_delta)`
    /// across all active universe members.
    #[must_use]
    pub fn evaluate_step(
        &self,
        candidates: &[UniverseCandidate],
        insights: &[AlphaInsight],
        current_weights: &[(SymbolId, f64)],
        current_drawdown_frac: f64,
    ) -> Vec<(SymbolId, f64, f64)> {
        let selected = self.universe_filter.select(candidates);
        if selected.is_empty() {
            return Vec::new();
        }

        // Map insights to selected universe
        let mut raw_weights: Vec<(UniverseCandidate, f64)> = selected
            .into_iter()
            .map(|cand| {
                let score = insights
                    .iter()
                    .find(|ins| ins.symbol == cand.symbol)
                    .map_or(0.0, |ins| ins.decayed_score(0.0));
                (cand, score)
            })
            .collect();

        // Stage 3: Portfolio construction
        match self.construction {
            PortfolioConstructionMethod::EqualWeight { gross_leverage } => {
                let active = raw_weights.iter().filter(|(_, s)| s.abs() > 1e-12).count();
                if active > 0 {
                    let unit = gross_leverage / (active as f64);
                    for (_, w) in &mut raw_weights {
                        *w = if *w > 1e-12 {
                            unit
                        } else if *w < -1e-12 {
                            -unit
                        } else {
                            0.0
                        };
                    }
                }
            }
            PortfolioConstructionMethod::InverseVolRiskParity {
                target_annual_vol,
                max_weight,
            } => {
                let inv_sum: f64 = raw_weights
                    .iter()
                    .filter(|(_, s)| s.abs() > 1e-12)
                    .map(|(c, _)| 1.0 / c.annual_vol.max(0.01))
                    .sum();
                if inv_sum > 0.0 {
                    let n_act = raw_weights.iter().filter(|(_, s)| s.abs() > 1e-12).count() as f64;
                    let div_scale = libm::sqrt(n_act.max(1.0));
                    for (c, w) in &mut raw_weights {
                        if w.abs() > 1e-12 {
                            let sign = w.signum();
                            let base_rp = (1.0 / c.annual_vol.max(0.01)) / inv_sum;
                            let vol_scaled =
                                base_rp * (target_annual_vol / c.annual_vol.max(0.01)) * div_scale;
                            *w = (sign * vol_scaled).clamp(-max_weight, max_weight);
                        }
                    }
                }
            }
            PortfolioConstructionMethod::DollarNeutralIrWeighted {
                gross_leverage,
                max_weight,
                turnover_buffer,
            } => {
                // Information-ratio score `score / vol`, centered to exact dollar neutrality!
                let mut irs: Vec<f64> = raw_weights
                    .iter()
                    .map(|(c, s)| *s / c.annual_vol.max(0.01))
                    .collect();
                let mean_ir = irs.iter().sum::<f64>() / (irs.len() as f64);
                for v in &mut irs {
                    *v -= mean_ir;
                }
                let l1: f64 = irs.iter().map(|v| v.abs()).sum();
                for (idx, (c, w)) in raw_weights.iter_mut().enumerate() {
                    let target = if l1 > 1e-12 {
                        ((irs[idx] / l1) * gross_leverage).clamp(-max_weight, max_weight)
                    } else {
                        0.0
                    };
                    let prev = current_weights
                        .iter()
                        .find(|(s, _)| *s == c.symbol)
                        .map_or(0.0, |(_, pw)| *pw);
                    *w = if (target - prev).abs() < turnover_buffer {
                        prev
                    } else {
                        target
                    };
                }
            }
        }

        // Stage 5: Risk Management Overlay (drawdown brake + single-name & gross caps)
        let dd = current_drawdown_frac.max(0.0);
        let dd_mult = if dd >= self.risk_overlay.drawdown_hard_stop {
            0.0
        } else if dd <= self.risk_overlay.drawdown_brake_start {
            1.0
        } else {
            let span = (self.risk_overlay.drawdown_hard_stop
                - self.risk_overlay.drawdown_brake_start)
                .max(1e-6);
            1.0 - ((dd - self.risk_overlay.drawdown_brake_start) / span)
        };

        for (_, w) in &mut raw_weights {
            *w = (*w * dd_mult).clamp(
                -self.risk_overlay.max_single_weight,
                self.risk_overlay.max_single_weight,
            );
        }
        let gross: f64 = raw_weights.iter().map(|(_, w)| w.abs()).sum();
        if gross > self.risk_overlay.max_gross_leverage && gross > 1e-12 {
            let scale = self.risk_overlay.max_gross_leverage / gross;
            for (_, w) in &mut raw_weights {
                *w *= scale;
            }
        }

        // Stage 4: Execution Child Slicing
        raw_weights
            .into_iter()
            .map(|(c, target_w)| {
                let prev = current_weights
                    .iter()
                    .find(|(s, _)| *s == c.symbol)
                    .map_or(0.0, |(_, pw)| *pw);
                let delta = target_w - prev;
                let child_delta = match self.execution {
                    ExecutionSlicingRule::Immediate => delta,
                    ExecutionSlicingRule::TwapSlices { slices } => delta / (slices.max(1) as f64),
                    ExecutionSlicingRule::MaxParticipation { max_pov_rate } => {
                        let cap = max_pov_rate.clamp(0.01, 0.5);
                        delta.clamp(-cap, cap)
                    }
                };
                (c.symbol, target_w, child_delta)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use stratyx_core::{OptionRight, PriceTicks, Result, SymbolId, UnixNanos};

    use crate::market_making::VolSurfaceSource;
    use crate::options_mm::{SviSmileSurface, american_baw_price, black76_price_and_greeks};
    use crate::pipeline::{
        AlphaInsight, ExecutionSlicingRule, ModularStrategyPipeline, PortfolioConstructionMethod,
        RiskOverlayConfig, UniverseCandidate, UniverseFilterConfig,
    };

    #[test]
    fn five_stage_pipeline_svi_chain_calibration_and_american_baw_options_pass() -> Result<()> {
        // 1. Standalone SVI calibration from raw option-chain quotes (ticks @ 100.0 scale)
        let quotes = [
            (9_000.0, 0.26),
            (9_500.0, 0.225),
            (10_000.0, 0.20),
            (10_500.0, 0.19),
            (11_000.0, 0.195),
        ];
        let svi = SviSmileSurface::calibrate_from_chain(10_000.0, UnixNanos(0), 0.25, &quotes)?;
        let atm_iv = svi
            .implied_vol(
                SymbolId::new("SPX")?,
                PriceTicks(10_000),
                UnixNanos(7_884_000_000_000_000),
                OptionRight::Call,
            )
            .unwrap_or(0.0);
        assert!((atm_iv - 0.20).abs() < 0.03);

        // 2. American Put early-exercise premium strictly >= European Put!
        let euro_put = black76_price_and_greeks(
            OptionRight::Put,
            100.0 * libm::exp(0.05 * 0.5),
            105.0,
            0.5,
            0.25,
            0.05,
        )
        .price;
        let amer_put = american_baw_price(OptionRight::Put, 100.0, 105.0, 0.5, 0.25, 0.05, 0.0);
        assert!(amer_put >= euro_put && amer_put >= 5.0);

        // 3. 5-Stage Institutional Pipeline (dollar-neutral + drawdown brake + TWAP child slicing)
        let aapl = SymbolId::new("AAPL")?;
        let msft = SymbolId::new("MSFT")?;
        let penny = SymbolId::new("PENNY")?;
        let pipe = ModularStrategyPipeline {
            universe_filter: UniverseFilterConfig::default(),
            construction: PortfolioConstructionMethod::DollarNeutralIrWeighted {
                gross_leverage: 2.0,
                max_weight: 1.0,
                turnover_buffer: 0.01,
            },
            execution: ExecutionSlicingRule::TwapSlices { slices: 4 },
            risk_overlay: RiskOverlayConfig::default(),
        };
        pipe.validate()?;
        let cands = [
            UniverseCandidate {
                symbol: aapl,
                price: 185.0,
                adv_notional: 80_000_000.0,
                spread_bps: 2.0,
                annual_vol: 0.22,
            },
            UniverseCandidate {
                symbol: msft,
                price: 420.0,
                adv_notional: 75_000_000.0,
                spread_bps: 2.0,
                annual_vol: 0.20,
            },
            UniverseCandidate {
                symbol: penny,
                price: 1.50, // Filtered out by Stage 1 min_price = $5.00!
                adv_notional: 500_000.0,
                spread_bps: 90.0,
                annual_vol: 0.80,
            },
        ];
        let insights = [
            AlphaInsight {
                symbol: aapl,
                expected_return: 0.04,
                confidence: 0.9,
                half_life_periods: 5.0,
            },
            AlphaInsight {
                symbol: msft,
                expected_return: -0.03,
                confidence: 0.8,
                half_life_periods: 5.0,
            },
        ];
        let out = pipe.evaluate_step(&cands, &insights, &[], 0.12); // 12% DD triggers 50% brake!
        assert_eq!(out.len(), 2);
        let net_exposure: f64 = out.iter().map(|(_, w, _)| *w).sum();
        assert!(net_exposure.abs() < 1e-9);
        assert!((out[0].2 - out[0].1 * 0.25).abs() < 1e-9); // 4-slice TWAP child delta = 25% of target!
        Ok(())
    }
}
