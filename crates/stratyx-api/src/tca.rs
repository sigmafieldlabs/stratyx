//! Standalone & post-trade Transaction Cost Analysis ([`Tca`]) front door computing Perold (1988)
//! 4-component Implementation Shortfall waterfalls, `+1s` markout toxicity, and MiFID II
//! Best-Execution [`VenueScorecard`]s.

use core::fmt;

use serde::{Deserialize, Serialize};
use stratyx_analytics::{
    ImplementationShortfallBreakdown, ImplementationShortfallInput, VenueScorecard,
    compute_venue_scorecards,
};
use stratyx_core::{Error, Result};
use stratyx_data::{FillRecordRow, parse_fills_csv};
use stratyx_reports::{ChartKind, ChartSeries, Report, ReportChart, ReportKpi, ReportTable};

use crate::show::Show;

/// Fluent post-trade Transaction Cost Analysis (`TCA`) builder.
#[derive(Debug, Clone)]
pub struct Tca {
    fills: Vec<FillRecordRow>,
    target_qty: Option<f64>,
    decision_price: Option<f64>,
    arrival_price: Option<f64>,
    horizon_close_price: Option<f64>,
}

impl Tca {
    /// Parses a post-trade fill blotter CSV (`fill_ns,venue,symbol,side,qty,fill_price,mid_at_fill,mid_plus_1s,fee_cash`).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] listing all invalid fill rows or if zero fills exist.
    pub fn from_fills_csv(csv_text: &str) -> Result<Self> {
        let fills = parse_fills_csv(csv_text)?;
        Self::from_fills(fills)
    }

    /// Starts a [`Tca`] analysis from in-memory [`FillRecordRow`] records.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `fills` is empty.
    pub fn from_fills(fills: Vec<FillRecordRow>) -> Result<Self> {
        if fills.is_empty() {
            return Err(Error::invalid("tca.fills", "fills blotter cannot be empty"));
        }
        Ok(Self {
            fills,
            target_qty: None,
            decision_price: None,
            arrival_price: None,
            horizon_close_price: None,
        })
    }

    /// Overrides original parent target quantity (`>= executed_qty`, enabling Opportunity Cost attribution).
    #[must_use]
    pub const fn target_qty(mut self, qty: f64) -> Self {
        self.target_qty = Some(qty);
        self
    }

    /// Sets Perold benchmark prices `(decision_price, arrival_price, horizon_close_price)`.
    #[must_use]
    pub const fn benchmarks(
        mut self,
        decision_price: f64,
        arrival_price: f64,
        horizon_close_price: f64,
    ) -> Self {
        self.decision_price = Some(decision_price);
        self.arrival_price = Some(arrival_price);
        self.horizon_close_price = Some(horizon_close_price);
        self
    }

    /// Evaluates Perold 4-part Implementation Shortfall, venue scorecards, and renders [`TcaRun`].
    ///
    /// # Errors
    ///
    /// Propagates [`ImplementationShortfallBreakdown::compute`] validation errors.
    pub fn build(self) -> Result<TcaRun> {
        let first = &self.fills[0];
        let side = first.side;
        let symbol = first.symbol;

        let exec_qty: f64 = self.fills.iter().map(|f| f.qty).sum();
        let vwap_fill: f64 =
            self.fills.iter().map(|f| f.qty * f.fill_price).sum::<f64>() / exec_qty.max(1e-12);
        let fees_cash: f64 = self.fills.iter().map(|f| f.fee_cash).sum();

        let first_mid = first.mid_at_fill;
        let last_mid = self.fills.last().map_or(first_mid, |f| f.mid_plus_1s);

        let decision_px = self.decision_price.unwrap_or(first_mid);
        let arrival_px = self.arrival_price.unwrap_or(first_mid);
        let close_px = self.horizon_close_price.unwrap_or(last_mid);
        let target_q = self.target_qty.unwrap_or(exec_qty).max(exec_qty);

        let shortfall = ImplementationShortfallBreakdown::compute(&ImplementationShortfallInput {
            side,
            target_qty: target_q,
            executed_qty: exec_qty,
            decision_price: decision_px,
            arrival_price: arrival_px,
            avg_fill_price: vwap_fill,
            horizon_close_price: close_px,
            explicit_fees_cash: fees_cash,
        })?;

        let ref_notional = (target_q * decision_px).max(1e-12);
        let to_bps = |cash: f64| (cash / ref_notional) * 10_000.0;
        let delay_bps = to_bps(shortfall.delay_cost_cash);
        let impact_bps = to_bps(shortfall.execution_impact_cash);
        let fee_bps = to_bps(shortfall.explicit_fees_cash);
        let opp_bps = to_bps(shortfall.opportunity_cost_cash);

        let scorecards = compute_venue_scorecards(&self.fills);
        let venue_labels: Vec<String> = scorecards.iter().map(|v| v.venue.clone()).collect();
        let venue_markouts: Vec<f64> = scorecards.iter().map(|v| v.net_markout_1s_bps).collect();

        let venue_rows: Vec<Vec<String>> = scorecards
            .iter()
            .map(|v| {
                vec![
                    v.venue.clone(),
                    v.fill_count.to_string(),
                    format!("{:.1}%", v.volume_share * 100.0),
                    format!("{:+.2} bps", v.spread_capture_bps),
                    format!("{:+.2} bps", v.adverse_selection_1s_bps),
                    format!("{:+.2} bps", v.net_rebate_bps),
                    format!("{:+.2} bps", v.net_markout_1s_bps),
                ]
            })
            .collect();

        let report = Report {
            title: format!("{symbol} {side:?} — Post-Trade TCA & Best-Execution Audit"),
            kicker: String::from("STRATYX TRANSACTION COST ANALYSIS"),
            meta: format!(
                "{} Fills across {} Venues | VWAP ${vwap_fill:.4}",
                self.fills.len(),
                scorecards.len()
            ),
            kpis: vec![
                ReportKpi {
                    label: String::from("Total Shortfall (IS)"),
                    value: format!("{:+.2} bps", shortfall.total_shortfall_bps),
                    subvalue: Some(format!("${:+.2}", shortfall.total_shortfall_cash)),
                },
                ReportKpi {
                    label: String::from("Market Impact + Slip"),
                    value: format!("{impact_bps:+.2} bps"),
                    subvalue: Some(format!("Delay {delay_bps:+.2} bps")),
                },
                ReportKpi {
                    label: String::from("Explicit Fees/Rebate"),
                    value: format!("{fee_bps:+.2} bps"),
                    subvalue: Some(format!("${fees_cash:+.2}")),
                },
                ReportKpi {
                    label: String::from("Fill Completion"),
                    value: format!("{:.1}%", (exec_qty / target_q) * 100.0),
                    subvalue: Some(format!("Opp {opp_bps:+.2} bps")),
                },
            ],
            charts: vec![
                ReportChart {
                    title: String::from("Perold (1988) Implementation Shortfall Attribution (bps)"),
                    subtitle: String::from(
                        "Delay + Market Impact + Explicit Fees + Unfilled Opportunity",
                    ),
                    x_labels: vec![
                        String::from("Delay"),
                        String::from("Impact"),
                        String::from("Fees"),
                        String::from("Opportunity"),
                    ],
                    kind: ChartKind::Waterfall,
                    series: vec![ChartSeries {
                        name: String::from("Shortfall (bps)"),
                        values: vec![delay_bps, impact_bps, fee_bps, opp_bps],
                    }],
                },
                ReportChart {
                    title: String::from("Net +1s Venue Markout PnL (bps)"),
                    subtitle: String::from(
                        "Spread capture + +1s adverse selection + net rebate by venue",
                    ),
                    x_labels: venue_labels,
                    kind: ChartKind::Bar,
                    series: vec![ChartSeries {
                        name: String::from("Net +1s Markout (bps)"),
                        values: venue_markouts,
                    }],
                },
            ],
            tables: vec![ReportTable {
                title: String::from("MiFID II RTS 27/28 Venue Execution Scorecard"),
                headers: vec![
                    String::from("Venue"),
                    String::from("Fills"),
                    String::from("Share"),
                    String::from("Spread"),
                    String::from("Adv +1s"),
                    String::from("Rebate"),
                    String::from("Net +1s"),
                ],
                rows: venue_rows,
            }],
            ..Report::default()
        };

        Ok(TcaRun {
            shortfall,
            venue_scorecards: scorecards,
            report,
        })
    }
}

/// Completed post-trade TCA audit combining Perold breakdown, venue scorecards, and `Report`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct TcaRun {
    /// Perold 4-part Implementation Shortfall breakdown.
    pub shortfall: ImplementationShortfallBreakdown,
    /// Per-venue execution quality and toxicity scorecards.
    pub venue_scorecards: Vec<VenueScorecard>,
    /// Presentation-ready blotter & HTML5 tearsheet.
    pub report: Report,
}

impl Show for TcaRun {
    fn report(&self) -> &Report {
        &self.report
    }
}

impl fmt::Display for TcaRun {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.report, f)
    }
}
