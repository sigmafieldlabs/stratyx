//! Agency execution mandate ([`OrderMandate`]), execution trajectory methods ([`ExecMethod`]),
//! and side-by-side multi-algorithm [`ExecutionComparison`] with inline-SVG tearsheets.

use core::fmt;

use serde::{Deserialize, Serialize};
use stratyx_core::{Error, Result, Side, SymbolId, ValidationReport};
use stratyx_execution::{
    MultiAssetAcSchedule, MultiAssetAcSpec, almgren_chriss_alpha_tilted_schedule,
    equity_u_shape_volume_profile, multi_asset_almgren_chriss_schedule,
    obizhaeva_wang_inventory_schedule, twap_inventory_schedule, vwap_inventory_schedule,
};
use stratyx_reports::{ChartKind, ChartSeries, Report, ReportChart, ReportKpi, ReportTable};

use crate::show::Show;

/// Declarative agency execution algorithm (`"type"`-tagged `snake_case` JSON).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ExecMethod {
    /// Time-Weighted Average Price (`TWAP`) uniform constant-rate liquidation.
    Twap,
    /// Historical U-shaped intraday Volume-Weighted Average Price (`VWAP`).
    Vwap {
        /// Intraday open/close U-shape volume curvature (`>= 0.0`, typical `1.2`).
        u_shape_curvature: f64,
    },
    /// Bounded Percentage-of-Volume (`POV`) participation schedule.
    Pov {
        /// Target market volume participation rate (`(0.0, 0.5]`).
        target_rate: f64,
    },
    /// Almgren–Chriss (2000) mean-variance optimal trajectory with optional short-term alpha tilt.
    AlmgrenChriss {
        /// Variance risk-aversion $\lambda > 0$.
        risk_aversion_lambda: f64,
        /// Expected drift per horizon unit (`0.0` for neutral benchmark).
        alpha_drift: f64,
    },
    /// Obizhaeva–Wang (2013) transient resilience optimal schedule with endpoint block impulses.
    ObizhaevaWang {
        /// Order-book exponential resilience rate $\rho > 0$.
        resilience_rho: f64,
    },
}

impl ExecMethod {
    /// Human-readable label for charts and blotter tables.
    #[must_use]
    pub fn label(&self) -> String {
        match self {
            Self::Twap => String::from("TWAP"),
            Self::Vwap { u_shape_curvature } => format!("VWAP (U={u_shape_curvature:.1})"),
            Self::Pov { target_rate } => format!("POV ({:.0}%)", target_rate * 100.0),
            Self::AlmgrenChriss {
                risk_aversion_lambda,
                alpha_drift,
            } => {
                if alpha_drift.abs() > 1e-9 {
                    format!("Almgren-Chriss (λ={risk_aversion_lambda:.0e}, α)")
                } else {
                    format!("Almgren-Chriss (λ={risk_aversion_lambda:.0e})")
                }
            }
            Self::ObizhaevaWang { resilience_rho } => {
                format!("Obizhaeva-Wang (ρ={resilience_rho:.2})")
            }
        }
    }
}

/// Validated institutional parent-order execution mandate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct OrderMandate {
    /// Traded symbol (`"AAPL"`, `"ESZ6"`, `"BTCUSDT"`).
    pub symbol: SymbolId,
    /// Parent order side (`Buy` or `Sell`).
    pub side: Side,
    /// Total shares/lots to execute (`> 0`).
    pub total_qty: f64,
    /// Execution horizon duration in minutes (`> 0`).
    pub horizon_minutes: f64,
    /// Number of discrete decision slices (`>= 2`).
    pub slices: usize,
    /// Arrival benchmark price (`> 0`).
    pub arrival_price: f64,
    /// Arithmetic price volatility per minute (`> 0`).
    pub volatility_per_min: f64,
    /// Temporary linear market-impact coefficient $\eta > 0$.
    pub temp_impact_eta: f64,
    /// Permanent market-impact coefficient $\gamma \ge 0$.
    pub perm_impact_gamma: f64,
}

impl OrderMandate {
    /// Starts a fluent [`OrderMandateBuilder`] for a `Buy` parent order.
    #[must_use]
    pub fn buy(symbol: &str, total_qty: f64) -> OrderMandateBuilder {
        OrderMandateBuilder::new(symbol, Side::Buy, total_qty)
    }

    /// Starts a fluent [`OrderMandateBuilder`] for a `Sell` parent order.
    #[must_use]
    pub fn sell(symbol: &str, total_qty: f64) -> OrderMandateBuilder {
        OrderMandateBuilder::new(symbol, Side::Sell, total_qty)
    }

    /// Solves coupled Multi-Asset Cross-Impact Matrix Almgren–Chriss basket execution (`U5`),
    /// capturing dynamic cross-asset hedging across `symbols`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `symbols.len()` mismatches `spec.initial_quantities.len()`
    /// or matrix constraints fail.
    pub fn solve_basket(symbols: &[&str], spec: &MultiAssetAcSpec) -> Result<BasketExecutionRun> {
        if symbols.len() != spec.initial_quantities.len() || symbols.is_empty() {
            return Err(Error::invalid(
                "basket.symbols",
                "symbols length must equal non-empty spec.initial_quantities length",
            ));
        }
        let mut sym_ids = Vec::with_capacity(symbols.len());
        for s in symbols {
            sym_ids.push(SymbolId::new(s)?);
        }
        let sched = multi_asset_almgren_chriss_schedule(spec)?;
        let k = sched.n_assets;
        let dt = spec.horizon_sec / (sched.steps as f64);

        let x_labels: Vec<String> = (0..=sched.steps)
            .map(|j| format!("{:.0}s", (j as f64) * dt))
            .collect();
        let series: Vec<ChartSeries> = (0..k)
            .map(|asset_idx| ChartSeries {
                name: sym_ids[asset_idx].to_string(),
                values: (0..=sched.steps)
                    .map(|step| sched.inventory_matrix[step * k + asset_idx])
                    .collect(),
            })
            .collect();

        let rows: Vec<Vec<String>> = (0..k)
            .map(|a| {
                let init_q = spec.initial_quantities[a];
                let mid_step = sched.steps / 2;
                let mid_q = sched.inventory_matrix[mid_step * k + a];
                let first_trade = sched.trade_list_matrix[a];
                vec![
                    sym_ids[a].to_string(),
                    format!("{init_q:+.1}"),
                    format!("{first_trade:+.1}"),
                    format!("{mid_q:+.1}"),
                    String::from("0.0"),
                ]
            })
            .collect();

        let report = Report {
            title: format!("Coupled {k}-Asset Cross-Impact Basket Execution"),
            kicker: String::from("STRATYX MATRIX ALMGREN-CHRISS"),
            meta: format!(
                "Horizon {:.0}s ({} slices) | λ={:.1e}",
                spec.horizon_sec, spec.steps, spec.risk_aversion
            ),
            kpis: vec![
                ReportKpi {
                    label: String::from("Basket Legs"),
                    value: format!("{k} Assets"),
                    subvalue: Some(format!("{} Slices", spec.steps)),
                },
                ReportKpi {
                    label: String::from("Expected Impact Cost"),
                    value: format!("${:.2}", sched.expected_impact_cost),
                    subvalue: Some(String::from("Temp + Perm Cross-Impact")),
                },
                ReportKpi {
                    label: String::from("Trajectory Std Risk"),
                    value: format!("${:.2}", libm::sqrt(sched.execution_variance)),
                    subvalue: Some(String::from("Coupled Covariance")),
                },
            ],
            charts: vec![ReportChart {
                title: String::from("Coupled Multi-Asset Remaining Inventory X(t)"),
                subtitle: String::from(
                    "Includes dynamic interior cross-hedging across correlated liquid instruments",
                ),
                x_labels,
                kind: ChartKind::Line,
                series,
            }],
            tables: vec![ReportTable {
                title: String::from("Basket Leg Trajectory Summary"),
                headers: vec![
                    String::from("Symbol"),
                    String::from("Initial"),
                    String::from("Slice 1 Trade"),
                    String::from("Mid-Horizon"),
                    String::from("Terminal"),
                ],
                rows,
            }],
            ..Report::default()
        };

        Ok(BasketExecutionRun {
            symbols: sym_ids,
            schedule: sched,
            report,
        })
    }

    /// Validates all mandate inputs into a multi-issue [`ValidationReport`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if any mandate field is invalid.
    pub fn validate(&self) -> Result<()> {
        let mut rep = ValidationReport::new();
        if !(self.total_qty > 0.0 && self.total_qty.is_finite()) {
            rep.push("mandate.total_qty", "must be finite and > 0");
        }
        if !(self.horizon_minutes > 0.0 && self.horizon_minutes.is_finite()) {
            rep.push("mandate.horizon_minutes", "must be finite and > 0");
        }
        if self.slices < 2 {
            rep.push("mandate.slices", "must be >= 2");
        }
        if !(self.arrival_price > 0.0 && self.arrival_price.is_finite()) {
            rep.push("mandate.arrival_price", "must be finite and > 0");
        }
        if !(self.volatility_per_min > 0.0 && self.volatility_per_min.is_finite()) {
            rep.push("mandate.volatility_per_min", "must be finite and > 0");
        }
        if !(self.temp_impact_eta > 0.0 && self.temp_impact_eta.is_finite()) {
            rep.push("mandate.temp_impact_eta", "must be finite and > 0");
        }
        if !(self.perm_impact_gamma >= 0.0 && self.perm_impact_gamma.is_finite()) {
            rep.push("mandate.perm_impact_gamma", "must be finite and >= 0");
        }
        rep.into_result()
    }

    /// Evaluates and compares `methods` against this mandate, producing exact child trajectories,
    /// expected Implementation Shortfall (`bps`), timing-risk standard deviation (`bps`), and a
    /// multi-series inline-SVG [`Report`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `methods` is empty or any trajectory parameter is invalid.
    pub fn compare(&self, methods: &[ExecMethod]) -> Result<ExecutionComparison> {
        self.validate()?;
        if methods.is_empty() {
            return Err(Error::invalid(
                "execution.methods",
                "requires at least one ExecMethod to compare",
            ));
        }

        let dt = self.horizon_minutes / (self.slices as f64);
        let notional = self.total_qty * self.arrival_price;
        let mut trajectories = Vec::with_capacity(methods.len());

        for method in methods {
            let inv = match *method {
                ExecMethod::Twap => twap_inventory_schedule(self.total_qty, self.slices)?,
                ExecMethod::Vwap { u_shape_curvature } => {
                    let prof = equity_u_shape_volume_profile(self.slices, u_shape_curvature)?;
                    vwap_inventory_schedule(self.total_qty, &prof)?
                }
                ExecMethod::Pov { target_rate } => {
                    if !(target_rate > 0.0 && target_rate <= 0.8) {
                        return Err(Error::invalid(
                            "exec_method.pov.target_rate",
                            "must lie in (0.0, 0.8]",
                        ));
                    }
                    // Project POV against expected intraday U-shape market volume
                    let prof = equity_u_shape_volume_profile(self.slices, 0.8)?;
                    let scaled: Vec<f64> = prof.iter().map(|w| w * target_rate).collect();
                    vwap_inventory_schedule(self.total_qty, &scaled)?
                }
                ExecMethod::AlmgrenChriss {
                    risk_aversion_lambda,
                    alpha_drift,
                } => almgren_chriss_alpha_tilted_schedule(
                    self.total_qty,
                    self.horizon_minutes,
                    self.slices,
                    self.volatility_per_min,
                    self.temp_impact_eta,
                    risk_aversion_lambda,
                    alpha_drift,
                )?,
                ExecMethod::ObizhaevaWang { resilience_rho } => obizhaeva_wang_inventory_schedule(
                    self.total_qty,
                    self.horizon_minutes,
                    self.slices,
                    resilience_rho,
                )?,
            };

            let mut trades = Vec::with_capacity(self.slices);
            let mut temp_cost = 0.0_f64;
            let mut var_cash = 0.0_f64;
            for k in 0..self.slices {
                let trade_k = (inv[k] - inv[k + 1]).max(0.0);
                trades.push(trade_k);
                temp_cost += self.temp_impact_eta * (trade_k * trade_k) / dt.max(1e-9);
                var_cash += (inv[k + 1] * inv[k + 1])
                    * (self.volatility_per_min * self.volatility_per_min)
                    * dt;
            }
            let perm_cost = 0.5 * self.perm_impact_gamma * self.total_qty * self.total_qty;
            let is_bps = ((perm_cost + temp_cost) / notional) * 10_000.0;
            let std_bps = (libm::sqrt(var_cash) / notional) * 10_000.0;

            trajectories.push(MethodTrajectoryResult {
                label: method.label(),
                remaining_inventory: inv,
                child_trade_sizes: trades,
                expected_shortfall_bps: is_bps,
                timing_risk_std_bps: std_bps,
            });
        }

        let best_cost = trajectories.iter().min_by(|a, b| {
            a.expected_shortfall_bps
                .total_cmp(&b.expected_shortfall_bps)
        });
        let lowest_risk = trajectories
            .iter()
            .min_by(|a, b| a.timing_risk_std_bps.total_cmp(&b.timing_risk_std_bps));

        let x_labels: Vec<String> = (0..=self.slices)
            .map(|k| format!("{:.0}m", (k as f64) * dt))
            .collect();
        let series: Vec<ChartSeries> = trajectories
            .iter()
            .map(|t| ChartSeries {
                name: t.label.clone(),
                values: t.remaining_inventory.clone(),
            })
            .collect();

        let rows: Vec<Vec<String>> = trajectories
            .iter()
            .map(|t| {
                let first_pct =
                    (t.child_trade_sizes.first().copied().unwrap_or(0.0) / self.total_qty) * 100.0;
                vec![
                    t.label.clone(),
                    format!("{:.2} bps", t.expected_shortfall_bps),
                    format!("{:.2} bps", t.timing_risk_std_bps),
                    format!("{first_pct:.1}%"),
                ]
            })
            .collect();

        let report = Report {
            title: format!(
                "{} {:?} {:.0} Shares — Execution Frontier",
                self.symbol, self.side, self.total_qty
            ),
            kicker: String::from("STRATYX OPTIMAL EXECUTION"),
            meta: format!(
                "Horizon {:.0}m ({} slices) | Arrival ${:.2}",
                self.horizon_minutes, self.slices, self.arrival_price
            ),
            kpis: vec![
                ReportKpi {
                    label: String::from("Parent Notional"),
                    value: format!("${notional:.0}"),
                    subvalue: Some(format!("{} slices", self.slices)),
                },
                ReportKpi {
                    label: String::from("Lowest Expected IS"),
                    value: best_cost.map_or_else(
                        || String::from("-"),
                        |b| format!("{:.2} bps", b.expected_shortfall_bps),
                    ),
                    subvalue: best_cost.map(|b| b.label.clone()),
                },
                ReportKpi {
                    label: String::from("Lowest Timing Risk"),
                    value: lowest_risk.map_or_else(
                        || String::from("-"),
                        |r| format!("{:.2} bps", r.timing_risk_std_bps),
                    ),
                    subvalue: lowest_risk.map(|r| r.label.clone()),
                },
                ReportKpi {
                    label: String::from("Schedules Evaluated"),
                    value: trajectories.len().to_string(),
                    subvalue: Some(String::from("AC / OW / VWAP / TWAP")),
                },
            ],
            charts: vec![ReportChart {
                title: String::from("Remaining Parent Inventory Trajectory x(t)"),
                subtitle: String::from(
                    "Shares remaining across discrete execution decision slices",
                ),
                x_labels,
                kind: ChartKind::Line,
                series,
            }],
            tables: vec![ReportTable {
                title: String::from("Pre-Trade Cost vs. Timing-Risk Efficient Frontier"),
                headers: vec![
                    String::from("Algorithm"),
                    String::from("Expected IS"),
                    String::from("Timing Std"),
                    String::from("Slice 1 Load"),
                ],
                rows,
            }],
            ..Report::default()
        };

        Ok(ExecutionComparison {
            mandate: self.clone(),
            trajectories,
            report,
        })
    }
}

/// Fluent builder for [`OrderMandate`] ending in `.build()?`.
#[derive(Debug, Clone)]
pub struct OrderMandateBuilder {
    symbol_raw: String,
    side: Side,
    total_qty: f64,
    horizon_minutes: f64,
    slices: usize,
    arrival_price: f64,
    volatility_per_min: f64,
    temp_impact_eta: f64,
    perm_impact_gamma: f64,
}

impl OrderMandateBuilder {
    fn new(symbol: &str, side: Side, total_qty: f64) -> Self {
        Self {
            symbol_raw: symbol.to_owned(),
            side,
            total_qty,
            horizon_minutes: 30.0,
            slices: 10,
            arrival_price: 100.0,
            volatility_per_min: 0.12,
            temp_impact_eta: 2.5e-5,
            perm_impact_gamma: 5.0e-6,
        }
    }

    /// Sets execution horizon duration in minutes and discrete slice count.
    #[must_use]
    pub const fn horizon(mut self, horizon_minutes: f64, slices: usize) -> Self {
        self.horizon_minutes = horizon_minutes;
        self.slices = slices;
        self
    }

    /// Sets arrival benchmark price (`> 0`).
    #[must_use]
    pub const fn arrival_price(mut self, price: f64) -> Self {
        self.arrival_price = price;
        self
    }

    /// Sets arithmetic price volatility per minute (`$/sqrt(min)`).
    #[must_use]
    pub const fn volatility_per_min(mut self, sigma: f64) -> Self {
        self.volatility_per_min = sigma;
        self
    }

    /// Sets Almgren–Chriss temporary ($\eta$) and permanent ($\gamma$) market-impact parameters.
    #[must_use]
    pub const fn impact(mut self, temp_eta: f64, perm_gamma: f64) -> Self {
        self.temp_impact_eta = temp_eta;
        self.perm_impact_gamma = perm_gamma;
        self
    }

    /// Validates all mandate fields and builds [`OrderMandate`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if symbol or economic parameters are invalid.
    pub fn build(self) -> Result<OrderMandate> {
        let symbol = SymbolId::new(&self.symbol_raw)?;
        let mandate = OrderMandate {
            symbol,
            side: self.side,
            total_qty: self.total_qty,
            horizon_minutes: self.horizon_minutes,
            slices: self.slices,
            arrival_price: self.arrival_price,
            volatility_per_min: self.volatility_per_min,
            temp_impact_eta: self.temp_impact_eta,
            perm_impact_gamma: self.perm_impact_gamma,
        };
        mandate.validate()?;
        Ok(mandate)
    }
}

/// Evaluated trajectory and pre-trade cost/risk metrics for a single [`ExecMethod`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct MethodTrajectoryResult {
    /// Method display label.
    pub label: String,
    /// Remaining parent inventory $x_0, x_1, \dots, x_N$ (`len == slices + 1`).
    pub remaining_inventory: Vec<f64>,
    /// Child trade quantities $n_1, \dots, n_N$ (`len == slices`).
    pub child_trade_sizes: Vec<f64>,
    /// Expected Implementation Shortfall cost in basis points of arrival notional.
    pub expected_shortfall_bps: f64,
    /// Timing-risk standard deviation in basis points of arrival notional.
    pub timing_risk_std_bps: f64,
}

/// Side-by-side multi-algorithm execution comparison output (`Display` + `.to_html()` + `.show()`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ExecutionComparison {
    /// Evaluated parent order mandate.
    pub mandate: OrderMandate,
    /// Per-algorithm liquidation trajectories and cost/risk numbers.
    pub trajectories: Vec<MethodTrajectoryResult>,
    /// Presentation-ready blotter & HTML5 tearsheet.
    pub report: Report,
}

impl Show for ExecutionComparison {
    fn report(&self) -> &Report {
        &self.report
    }
}

impl fmt::Display for ExecutionComparison {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.report, f)
    }
}

/// Coupled Multi-Asset Cross-Impact Matrix Almgren–Chriss basket execution output (`U5`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct BasketExecutionRun {
    /// Basket leg symbols.
    pub symbols: Vec<SymbolId>,
    /// Optimal coupled inventory & trade-list matrices.
    pub schedule: MultiAssetAcSchedule,
    /// Presentation-ready blotter & HTML5 tearsheet.
    pub report: Report,
}

impl Show for BasketExecutionRun {
    fn report(&self) -> &Report {
        &self.report
    }
}

impl fmt::Display for BasketExecutionRun {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.report, f)
    }
}
