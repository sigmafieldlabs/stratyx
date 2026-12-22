//! Point-in-Time (`PIT`) fundamental timelines and backward corporate-action bar adjusters (`DA02`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use stratyx_core::{Error, Result, SymbolId, UnixNanos};

use crate::bars::Bar;

/// Point-in-time fundamental metric observation guarded against look-ahead bias.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct FundamentalPoint {
    /// Issuer or security symbol.
    pub symbol: SymbolId,
    /// Fiscal period end timestamp (`period_end_ns`).
    pub period_end_ns: UnixNanos,
    /// Public filing / wire release timestamp (`known_at_ns >= period_end_ns`).
    pub known_at_ns: UnixNanos,
    /// Standardized fundamental metric key (for example `"book_to_market"`, `"roe_ttm"`).
    pub metric: String,
    /// Reported or restatement-tagged metric value.
    pub value: f64,
}

impl FundamentalPoint {
    /// Validates and constructs a look-ahead-safe [`FundamentalPoint`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `known_at_ns < period_end_ns`, `metric` is empty, or
    /// `value` is non-finite.
    pub fn new(
        symbol: SymbolId,
        period_end_ns: UnixNanos,
        known_at_ns: UnixNanos,
        metric: impl Into<String>,
        value: f64,
    ) -> Result<Self> {
        if known_at_ns < period_end_ns {
            return Err(Error::invalid(
                "fundamental.known_at_ns",
                "known_at_ns cannot precede period_end_ns (look-ahead bias violation)",
            ));
        }
        let metric = metric.into();
        if metric.trim().is_empty() {
            return Err(Error::invalid(
                "fundamental.metric",
                "metric key must be non-empty",
            ));
        }
        if !value.is_finite() {
            return Err(Error::invalid("fundamental.value", "value must be finite"));
        }
        Ok(Self {
            symbol,
            period_end_ns,
            known_at_ns,
            metric,
            value,
        })
    }

    /// Returns `true` if this observation was publicly known at `as_of_ns`.
    #[must_use]
    pub const fn is_visible_at(&self, as_of_ns: UnixNanos) -> bool {
        self.known_at_ns.0 <= as_of_ns.0
    }
}

/// Point-in-time (`PIT`) indexed fundamental store resolving the latest filing known at `as_of_ns`,
/// including restatements without ever leaking future filings.
#[derive(Debug, Clone, Default)]
pub struct FundamentalTimeline {
    by_key: BTreeMap<(SymbolId, String), Vec<FundamentalPoint>>,
}

impl FundamentalTimeline {
    /// Creates an empty [`FundamentalTimeline`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Inserts a validated [`FundamentalPoint`] and maintains `known_at_ns` chronological order.
    pub fn insert(&mut self, point: FundamentalPoint) {
        let series = self
            .by_key
            .entry((point.symbol, point.metric.clone()))
            .or_default();
        series.push(point);
        series.sort_by(|a, b| {
            a.known_at_ns
                .cmp(&b.known_at_ns)
                .then_with(|| a.period_end_ns.cmp(&b.period_end_ns))
        });
    }

    /// Queries the most recently filed observation of `(symbol, metric)` publicly visible at
    /// `as_of_ns` (`known_at_ns <= as_of_ns`) in $O(\log K)$ time.
    #[must_use]
    pub fn query_as_of(
        &self,
        symbol: SymbolId,
        metric: &str,
        as_of_ns: UnixNanos,
    ) -> Option<&FundamentalPoint> {
        let series = self.by_key.get(&(symbol, metric.to_owned()))?;
        let upper = series.partition_point(|pt| pt.known_at_ns <= as_of_ns);
        if upper == 0 {
            None
        } else {
            Some(&series[upper - 1])
        }
    }

    /// Extracts a cross-sectional snapshot map `SymbolId -> value` across all symbols for `metric`
    /// visible at `as_of_ns`.
    #[must_use]
    pub fn cross_section_as_of(
        &self,
        metric: &str,
        as_of_ns: UnixNanos,
    ) -> BTreeMap<SymbolId, f64> {
        let mut out = BTreeMap::new();
        for ((sym, m), series) in &self.by_key {
            if m == metric {
                let upper = series.partition_point(|pt| pt.known_at_ns <= as_of_ns);
                if upper > 0 {
                    out.insert(*sym, series[upper - 1].value);
                }
            }
        }
        out
    }
}

/// Equity or ETF corporate-action adjustment event.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum CorporateAction {
    /// Forward or reverse share split (`numerator / denominator`, e.g. `4 / 1` for 4-for-1 split).
    Split {
        /// Ex-date effective timestamp.
        ex_date_ns: UnixNanos,
        /// Split numerator (`new_shares > 0`).
        numerator: u32,
        /// Split denominator (`old_shares > 0`).
        denominator: u32,
    },
    /// Cash dividend distribution expressed in raw tick units (`dividend / tick_size`).
    CashDividendTicks {
        /// Ex-dividend timestamp.
        ex_date_ns: UnixNanos,
        /// Gross dividend amount in instrument price-tick units.
        dividend_ticks: f64,
    },
}

impl CorporateAction {
    const fn ex_date_ns(&self) -> UnixNanos {
        match *self {
            Self::Split { ex_date_ns, .. } | Self::CashDividendTicks { ex_date_ns, .. } => {
                ex_date_ns
            }
        }
    }
}

/// Split- and total-return-dividend-adjusted floating-point OHLCV bar for continuous signal math.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct AdjustedBar {
    /// Instrument symbol.
    pub symbol: SymbolId,
    /// Bar close timestamp.
    pub close_ns: UnixNanos,
    /// Backward-adjusted open in tick units.
    pub open_ticks: f64,
    /// Backward-adjusted high in tick units.
    pub high_ticks: f64,
    /// Backward-adjusted low in tick units.
    pub low_ticks: f64,
    /// Backward-adjusted close in tick units.
    pub close_ticks: f64,
    /// Split-adjusted share/lot volume preserving dollar turnover (`raw_vol * split_ratio`).
    pub adjusted_volume: f64,
}

/// Computes backward split- and proportional-dividend-adjusted bars from chronological `raw_bars`
/// so the latest bar matches live unadjusted market prices while historical returns stay continuous.
///
/// # Errors
///
/// Returns [`Error::Validation`] if any split has zero numerator or denominator.
pub fn adjust_bars_backward(
    raw_bars: &[Bar],
    actions: &[CorporateAction],
) -> Result<Vec<AdjustedBar>> {
    if raw_bars.is_empty() {
        return Ok(Vec::new());
    }
    for act in actions {
        if let CorporateAction::Split {
            numerator,
            denominator,
            ..
        } = *act
            && (numerator == 0 || denominator == 0)
        {
            return Err(Error::invalid(
                "corporate_action.split",
                "split numerator and denominator must both be >= 1",
            ));
        }
    }

    let mut sorted_actions = actions.to_vec();
    sorted_actions.sort_by_key(CorporateAction::ex_date_ns);

    let n = raw_bars.len();
    let mut out = vec![
        AdjustedBar {
            symbol: raw_bars[0].symbol,
            close_ns: UnixNanos::ZERO,
            open_ticks: 0.0,
            high_ticks: 0.0,
            low_ticks: 0.0,
            close_ticks: 0.0,
            adjusted_volume: 0.0,
        };
        n
    ];

    let mut price_factor = 1.0_f64;
    let mut vol_factor = 1.0_f64;
    let mut act_cursor = sorted_actions.len();

    for idx in (0..n).rev() {
        let bar = raw_bars[idx];
        // Any corporate action whose ex_date lies strictly AFTER `bar.close_ns` (and <= next bar)
        // retroactively scales bars at or before `idx`!
        while act_cursor > 0 && sorted_actions[act_cursor - 1].ex_date_ns() > bar.close_ns {
            act_cursor -= 1;
            match sorted_actions[act_cursor] {
                CorporateAction::Split {
                    numerator,
                    denominator,
                    ..
                } => {
                    let ratio = f64::from(numerator) / f64::from(denominator);
                    price_factor /= ratio;
                    vol_factor *= ratio;
                }
                CorporateAction::CashDividendTicks { dividend_ticks, .. } => {
                    let prior_close = (bar.close.0 as f64).max(1e-9);
                    let div_factor =
                        ((prior_close - dividend_ticks) / prior_close).clamp(0.01, 1.0);
                    price_factor *= div_factor;
                }
            }
        }

        out[idx] = AdjustedBar {
            symbol: bar.symbol,
            close_ns: bar.close_ns,
            open_ticks: (bar.open.0 as f64) * price_factor,
            high_ticks: (bar.high.0 as f64) * price_factor,
            low_ticks: (bar.low.0 as f64) * price_factor,
            close_ticks: (bar.close.0 as f64) * price_factor,
            adjusted_volume: (bar.volume.0 as f64) * vol_factor,
        };
    }

    Ok(out)
}
