//! Thin `PyO3` (`abi3-py310`) Python bindings for **Stratyx** (`U7`).
//!
//! Exposes the full Tier-1 Practitioner Front Door (`Feed`, `Universe`, `WalkForwardRun`,
//! `BasketExecutionRun`, `Tca`, `Report`, `datasets`) plus Tier-2 quantitative kernels (Johansen
//! VECM cointegration, Hawkes MLE calibration, American BAW options, SVI smile calibration, and
//! institutional `PortfolioRiskMetrics`), releasing the Python GIL (`py.detach`) across heavy
//! workloads and surfacing structured multi-issue `ValidationReport` diagnostics.

use ::stratyx::{
    BacktestRun, BasketExecutionRun, Error as StrxError, ExecMethod, ExecutionComparison, Feed,
    OrderMandate, ReplayRun, Report, ReportTheme, RiskPolicy, Show, StrategyComparison,
    StrategySpec, Tca, TcaRun, Universe, WalkForwardRun,
    analytics::PortfolioRiskMetrics,
    book::{OrderFlags, TimeInForce, TopOfBook},
    core::{ClientOrderId, LotQty, OptionRight, PriceTicks, Side, SymbolId, UnixNanos, VenueId},
    data::BarSpec,
    datasets, evaluate_tca_json as core_evaluate_tca_json,
    execution::{MultiAssetAcSpec, almgren_chriss_inventory_schedule},
    oms::OrderType,
    render_tearsheet_from_json,
    signals::{fit_hawkes_mle, fit_johansen_cointegration},
    sim::{MftSimulationConfig, MultiAssetEventSimulator, ValidationSplitMode},
    simulate_concentrated_amm as core_simulate_concentrated_amm,
    strategy::{
        OrderCommand, Strategy as EngineStrategy, StrategyContext, SviSmileSurface,
        VolSurfaceSource, american_baw_price, canonical_strategy_templates,
    },
    version as core_version,
};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

mod script_py;

const VALIDATION_PREFIX: &str = "STRX_VALIDATION_JSON:";

fn to_py_err(error: StrxError) -> PyErr {
    match error {
        StrxError::Validation(report) => {
            let encoded =
                serde_json::to_string(&report.issues).unwrap_or_else(|_| String::from("[]"));
            PyValueError::new_err(format!("{VALIDATION_PREFIX}{encoded}\n{report}"))
        }
        other => PyValueError::new_err(other.to_string()),
    }
}

fn parse_json_err<T: serde::de::DeserializeOwned>(field: &str, raw: &str) -> Result<T, PyErr> {
    serde_json::from_str(raw).map_err(|e| to_py_err(StrxError::invalid(field, e.to_string())))
}

fn to_json_err<T: serde::Serialize>(val: &T) -> PyResult<String> {
    serde_json::to_string(val)
        .map_err(|e| to_py_err(StrxError::invalid("json_serialize", e.to_string())))
}

/// Self-contained 80-column desk blotter and light/dark inline-SVG HTML5 tearsheet.
#[pyclass(name = "Report")]
#[derive(Clone)]
pub(crate) struct PyReport {
    blotter_text: String,
    html_body: String,
    report_json: String,
}

impl PyReport {
    fn from_core(rep: &Report) -> PyResult<Self> {
        Ok(Self {
            blotter_text: rep.to_text(),
            html_body: rep.to_html(),
            report_json: to_json_err(rep)?,
        })
    }
}

#[pymethods]
impl PyReport {
    fn text(&self) -> &str {
        &self.blotter_text
    }

    fn to_text(&self) -> &str {
        &self.blotter_text
    }

    fn to_html(&self) -> &str {
        &self.html_body
    }

    fn html(&self) -> &str {
        &self.html_body
    }

    fn to_json(&self) -> &str {
        &self.report_json
    }

    fn _repr_html_(&self) -> &str {
        &self.html_body
    }

    fn __str__(&self) -> &str {
        &self.blotter_text
    }
}

/// Completed queue-position-aware L3 strategy replay output.
#[pyclass(name = "NativeReplayRun")]
#[derive(Clone)]
struct PyReplayRun {
    inner: ReplayRun,
}

#[pymethods]
impl PyReplayRun {
    #[getter]
    fn net_pnl_cash(&self) -> f64 {
        self.inner.results.net_pnl_cash
    }

    #[getter]
    fn fill_count(&self) -> u64 {
        self.inner.results.fill_count
    }

    #[getter]
    fn maker_fill_ratio(&self) -> f64 {
        self.inner.results.maker_fill_ratio
    }

    #[getter]
    fn final_inventory_lots(&self) -> i64 {
        self.inner.results.final_inventory_lots
    }

    #[getter]
    fn cancel_reject_races(&self) -> u64 {
        self.inner.results.cancel_reject_races
    }

    fn mid_prices(&self) -> Vec<f64> {
        self.inner.results.mid_price_series.clone()
    }

    fn inventories(&self) -> Vec<f64> {
        self.inner.results.inventory_series.clone()
    }

    fn results_json(&self) -> PyResult<String> {
        to_json_err(&self.inner.results)
    }

    fn report(&self) -> PyResult<PyReport> {
        PyReport::from_core(&self.inner.report)
    }

    fn text(&self) -> String {
        self.inner.to_text()
    }

    fn to_html(&self) -> String {
        self.inner.to_html()
    }
}

/// Multi-algorithm agency execution frontier comparison output.
#[pyclass(name = "NativeExecutionComparison")]
#[derive(Clone)]
struct PyExecutionComparison {
    inner: ExecutionComparison,
}

#[pymethods]
impl PyExecutionComparison {
    fn trajectories_json(&self) -> PyResult<String> {
        to_json_err(&self.inner.trajectories)
    }

    fn report(&self) -> PyResult<PyReport> {
        PyReport::from_core(&self.inner.report)
    }

    fn text(&self) -> String {
        self.inner.to_text()
    }

    fn to_html(&self) -> String {
        self.inner.to_html()
    }
}

/// Coupled Multi-Asset Cross-Impact Matrix Almgren-Chriss basket execution output.
#[pyclass(name = "NativeBasketExecutionRun")]
#[derive(Clone)]
struct PyBasketExecutionRun {
    inner: BasketExecutionRun,
}

#[pymethods]
impl PyBasketExecutionRun {
    #[getter]
    fn n_assets(&self) -> usize {
        self.inner.schedule.n_assets
    }

    #[getter]
    fn steps(&self) -> usize {
        self.inner.schedule.steps
    }

    #[getter]
    fn expected_impact_cost(&self) -> f64 {
        self.inner.schedule.expected_impact_cost
    }

    #[getter]
    fn execution_variance(&self) -> f64 {
        self.inner.schedule.execution_variance
    }

    fn inventory_matrix(&self) -> Vec<f64> {
        self.inner.schedule.inventory_matrix.clone()
    }

    fn trade_list_matrix(&self) -> Vec<f64> {
        self.inner.schedule.trade_list_matrix.clone()
    }

    fn report(&self) -> PyResult<PyReport> {
        PyReport::from_core(&self.inner.report)
    }

    fn text(&self) -> String {
        self.inner.to_text()
    }

    fn to_html(&self) -> String {
        self.inner.to_html()
    }
}

/// High-level single-instrument L3/DBN/Parquet/Bar market feed.
#[pyclass(name = "NativeFeed")]
#[derive(Clone)]
struct PyFeed {
    inner: Feed,
}

#[pymethods]
impl PyFeed {
    #[staticmethod]
    #[pyo3(signature = (csv_text, price_scale=100.0))]
    fn from_l3_csv(py: Python<'_>, csv_text: &str, price_scale: f64) -> PyResult<Self> {
        let inner = py
            .detach(|| Feed::from_l3_csv(csv_text, price_scale))
            .map_err(to_py_err)?;
        Ok(Self { inner })
    }

    #[staticmethod]
    #[pyo3(signature = (csv_text, price_scale=100.0))]
    fn from_bars_csv(py: Python<'_>, csv_text: &str, price_scale: f64) -> PyResult<Self> {
        let inner = py
            .detach(|| Feed::from_bars_csv(csv_text, price_scale))
            .map_err(to_py_err)?;
        Ok(Self { inner })
    }

    #[staticmethod]
    fn from_dbn_bytes(
        py: Python<'_>,
        symbol: &str,
        raw_bytes: &[u8],
        tick_1e9: i64,
    ) -> PyResult<Self> {
        let sym = SymbolId::new(symbol).map_err(to_py_err)?;
        let inner = py
            .detach(|| Feed::from_dbn_bytes(sym, raw_bytes, tick_1e9))
            .map_err(to_py_err)?;
        Ok(Self { inner })
    }

    #[staticmethod]
    fn from_framed_dbn(
        py: Python<'_>,
        fallback_symbol: &str,
        raw_or_zst: &[u8],
        tick_1e9: i64,
    ) -> PyResult<Self> {
        let sym = SymbolId::new(fallback_symbol).map_err(to_py_err)?;
        let inner = py
            .detach(|| Feed::from_framed_dbn(sym, raw_or_zst, tick_1e9))
            .map_err(to_py_err)?;
        Ok(Self { inner })
    }

    #[staticmethod]
    #[pyo3(signature = (parquet_bytes, price_scale=100.0))]
    fn from_book_events_parquet(
        py: Python<'_>,
        parquet_bytes: &[u8],
        price_scale: f64,
    ) -> PyResult<Self> {
        #[cfg(not(target_family = "wasm"))]
        {
            let inner = py
                .detach(|| Feed::from_book_events_parquet(parquet_bytes, price_scale))
                .map_err(to_py_err)?;
            Ok(Self { inner })
        }
        #[cfg(target_family = "wasm")]
        {
            let _ = (py, parquet_bytes, price_scale);
            Err(to_py_err(StrxError::invalid(
                "parquet_bytes",
                "Parquet binary decoding is disabled in WebAssembly/Pyodide builds; use Feed.from_l3_csv, Feed.from_bars_csv, or Feed.from_dbn_bytes",
            )))
        }
    }

    #[staticmethod]
    fn dataset_l3_equity(py: Python<'_>) -> PyResult<Self> {
        let inner = py.detach(datasets::l3_equity_feed).map_err(to_py_err)?;
        Ok(Self { inner })
    }

    #[staticmethod]
    fn dataset_l3_crypto_perp(py: Python<'_>) -> PyResult<Self> {
        let inner = py
            .detach(datasets::l3_crypto_perp_feed)
            .map_err(to_py_err)?;
        Ok(Self { inner })
    }

    #[staticmethod]
    fn dataset_l3_fx_spot(py: Python<'_>) -> PyResult<Self> {
        let inner = py.detach(datasets::l3_fx_spot_feed).map_err(to_py_err)?;
        Ok(Self { inner })
    }

    #[getter]
    fn symbol(&self) -> String {
        self.inner.symbol().to_string()
    }

    fn event_count(&self) -> usize {
        self.inner.events().len()
    }

    fn resample_json(&self, py: Python<'_>, bar_spec_json: &str) -> PyResult<String> {
        let spec: BarSpec = parse_json_err("bar_spec", bar_spec_json)?;
        let f = self.inner.clone();
        let bars = py.detach(move || f.resample(spec));
        to_json_err(&bars)
    }

    #[pyo3(signature = (strategy_json, risk_json=None))]
    fn replay(
        &self,
        py: Python<'_>,
        strategy_json: &str,
        risk_json: Option<&str>,
    ) -> PyResult<PyReplayRun> {
        let strat: StrategySpec = parse_json_err("strategy_spec", strategy_json)?;
        let risk: RiskPolicy = match risk_json {
            Some(r) => parse_json_err("risk_policy", r)?,
            None => RiskPolicy::institutional_default(),
        };
        let feed_clone = self.inner.clone();
        let out = py
            .detach(move || feed_clone.replay(strat).risk_policy(risk).build())
            .map_err(to_py_err)?;
        Ok(PyReplayRun { inner: out })
    }

    #[pyo3(signature = (name, handler, risk_json=None))]
    fn replay_custom(
        &self,
        py: Python<'_>,
        name: &str,
        handler: Bound<'_, PyAny>,
        risk_json: Option<&str>,
    ) -> PyResult<PyReplayRun> {
        let risk: RiskPolicy = match risk_json {
            Some(r) => parse_json_err("risk_policy", r)?,
            None => RiskPolicy::institutional_default(),
        };
        let mut bridge = PyCallbackStrategy {
            py,
            handler,
            symbol: self.inner.symbol(),
            price_scale: self.inner.price_scale(),
            inventory_lots: 0,
            order_sides: Vec::new(),
            callback_err: None,
        };
        let out = self
            .inner
            .replay_custom(name, &mut bridge)
            .risk_policy(risk)
            .build();
        if let Some(err) = bridge.callback_err {
            return Err(err);
        }
        Ok(PyReplayRun {
            inner: out.map_err(to_py_err)?,
        })
    }

    fn compare_execution(
        &self,
        py: Python<'_>,
        mandate_json: &str,
        methods_json: &str,
    ) -> PyResult<PyExecutionComparison> {
        let mandate: OrderMandate = parse_json_err("order_mandate", mandate_json)?;
        let methods: Vec<ExecMethod> = parse_json_err("exec_methods", methods_json)?;
        let feed_clone = self.inner.clone();
        let out = py
            .detach(move || feed_clone.compare_execution(&mandate, &methods))
            .map_err(to_py_err)?;
        Ok(PyExecutionComparison { inner: out })
    }
}

/// Completed multi-asset vectorised backtest output.
#[pyclass(name = "NativeBacktestRun")]
#[derive(Clone)]
struct PyBacktestRun {
    inner: BacktestRun,
}

#[pymethods]
impl PyBacktestRun {
    #[getter]
    fn annualized_sharpe(&self) -> f64 {
        self.inner.results.annualized_sharpe
    }

    #[getter]
    fn probabilistic_sharpe_prob(&self) -> f64 {
        self.inner.results.probabilistic_sharpe_prob
    }

    #[getter]
    fn max_drawdown_pct(&self) -> f64 {
        self.inner.results.max_drawdown_pct
    }

    #[getter]
    fn final_equity(&self) -> f64 {
        self.inner.results.final_equity
    }

    #[getter]
    fn total_cost_cash(&self) -> f64 {
        self.inner.results.total_cost_cash
    }

    fn equity_curve(&self) -> Vec<f64> {
        self.inner.results.equity_curve.clone()
    }

    fn net_returns(&self) -> Vec<f64> {
        self.inner.results.net_returns.clone()
    }

    fn results_json(&self) -> PyResult<String> {
        to_json_err(&self.inner.results)
    }

    fn report(&self) -> PyResult<PyReport> {
        PyReport::from_core(&self.inner.report)
    }

    fn text(&self) -> String {
        self.inner.to_text()
    }

    fn to_html(&self) -> String {
        self.inner.to_html()
    }
}

/// Multi-strategy tournament output with `DSR` and `CSCV / PBO` overfitting probability.
#[pyclass(name = "NativeStrategyComparison")]
#[derive(Clone)]
struct PyStrategyComparison {
    inner: StrategyComparison,
}

#[pymethods]
impl PyStrategyComparison {
    #[getter]
    fn pbo(&self) -> Option<f64> {
        self.inner.cscv_pbo.as_ref().map(|c| c.pbo)
    }

    fn candidates_json(&self) -> PyResult<String> {
        to_json_err(&self.inner.candidates)
    }

    fn cscv_json(&self) -> PyResult<String> {
        to_json_err(&self.inner.cscv_pbo)
    }

    fn report(&self) -> PyResult<PyReport> {
        PyReport::from_core(&self.inner.report)
    }

    fn text(&self) -> String {
        self.inner.to_text()
    }

    fn to_html(&self) -> String {
        self.inner.to_html()
    }
}

/// Out-of-sample Walk-Forward or Holdout validation output.
#[pyclass(name = "NativeWalkForwardRun")]
#[derive(Clone)]
struct PyWalkForwardRun {
    inner: WalkForwardRun,
}

#[pymethods]
impl PyWalkForwardRun {
    #[getter]
    fn oos_sharpe(&self) -> f64 {
        self.inner.validation.oos_sharpe
    }

    #[getter]
    fn mean_is_sharpe(&self) -> f64 {
        self.inner.validation.mean_is_sharpe
    }

    #[getter]
    fn sharpe_retention_ratio(&self) -> f64 {
        self.inner.validation.sharpe_retention_ratio
    }

    fn oos_equity_curve(&self) -> Vec<f64> {
        self.inner.validation.oos_result.equity_curve.clone()
    }

    fn folds_json(&self) -> PyResult<String> {
        to_json_err(&self.inner.validation.folds)
    }

    fn report(&self) -> PyResult<PyReport> {
        PyReport::from_core(&self.inner.report)
    }

    fn text(&self) -> String {
        self.inner.to_text()
    }

    fn to_html(&self) -> String {
        self.inner.to_html()
    }
}

/// Aligned multi-asset bar & Point-in-Time (`PIT`) fundamental research universe.
#[pyclass(name = "NativeUniverse")]
#[derive(Clone)]
struct PyUniverse {
    inner: Universe,
}

#[pymethods]
impl PyUniverse {
    #[staticmethod]
    #[pyo3(signature = (bars_csv, price_scale=100.0, fundamentals_csv=None, linear_cost_bps=4, sqrt_impact_y=0.35, benchmark_bars_csv=None))]
    fn from_csv(
        py: Python<'_>,
        bars_csv: &str,
        price_scale: f64,
        fundamentals_csv: Option<&str>,
        linear_cost_bps: i32,
        sqrt_impact_y: f64,
        benchmark_bars_csv: Option<&str>,
    ) -> PyResult<Self> {
        let inner = py
            .detach(|| {
                let mut b = Universe::builder()
                    .bars_csv(bars_csv, price_scale)
                    .transaction_costs(linear_cost_bps, sqrt_impact_y);
                if let Some(f) = fundamentals_csv {
                    b = b.fundamentals_csv(f);
                }
                if let Some(bm) = benchmark_bars_csv {
                    b = b.benchmark_bars_csv(bm, price_scale);
                }
                b.build()
            })
            .map_err(to_py_err)?;
        Ok(Self { inner })
    }

    #[staticmethod]
    fn dataset_multi_asset(py: Python<'_>) -> PyResult<Self> {
        let inner = py
            .detach(datasets::multi_asset_universe)
            .map_err(to_py_err)?;
        Ok(Self { inner })
    }

    #[staticmethod]
    fn dataset_macro_futures(py: Python<'_>) -> PyResult<Self> {
        let inner = py
            .detach(datasets::multi_asset_macro_futures_universe)
            .map_err(to_py_err)?;
        Ok(Self { inner })
    }

    #[staticmethod]
    fn dataset_rates_credit_rv(py: Python<'_>) -> PyResult<Self> {
        let inner = py
            .detach(datasets::rates_credit_rv_universe)
            .map_err(to_py_err)?;
        Ok(Self { inner })
    }

    fn symbols(&self) -> Vec<String> {
        self.inner
            .symbols()
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    fn benchmark_names(&self) -> Vec<String> {
        self.inner
            .benchmark_names()
            .into_iter()
            .map(ToOwned::to_owned)
            .collect()
    }

    #[getter]
    fn n_periods(&self) -> usize {
        self.inner.n_periods()
    }

    fn close_prices(&self) -> Vec<f64> {
        self.inner.close_prices().to_vec()
    }

    fn period_returns(&self) -> Vec<f64> {
        self.inner.period_returns().to_vec()
    }

    fn close_timestamps(&self) -> Vec<u64> {
        self.inner
            .close_timestamps()
            .iter()
            .map(|ts| ts.0)
            .collect()
    }

    fn fundamental_as_of(
        &self,
        symbol: &str,
        metric: &str,
        as_of_ns: u64,
    ) -> PyResult<Option<f64>> {
        let sym = SymbolId::new(symbol).map_err(to_py_err)?;
        Ok(self
            .inner
            .fundamental_as_of(sym, metric, UnixNanos(as_of_ns)))
    }

    #[pyo3(signature = (strategy_json, initial_equity=1_000_000.0, periods_per_year=252.0, benchmark=None, benchmark_returns=None))]
    fn backtest(
        &self,
        py: Python<'_>,
        strategy_json: &str,
        initial_equity: f64,
        periods_per_year: f64,
        benchmark: Option<String>,
        benchmark_returns: Option<(String, Vec<f64>)>,
    ) -> PyResult<PyBacktestRun> {
        let strat: StrategySpec = parse_json_err("strategy_spec", strategy_json)?;
        let u = self.inner.clone();
        let out = py
            .detach(move || {
                let mut b = u
                    .backtest(strat)
                    .initial_equity(initial_equity)
                    .periods_per_year(periods_per_year);
                if let Some((bm_name, bm_rets)) = benchmark_returns {
                    b = b.benchmark_returns(&bm_name, bm_rets);
                } else if let Some(bm_name) = benchmark {
                    b = b.benchmark(&bm_name);
                }
                b.build()
            })
            .map_err(to_py_err)?;
        Ok(PyBacktestRun { inner: out })
    }

    fn compare(&self, py: Python<'_>, candidates_json: &str) -> PyResult<PyStrategyComparison> {
        let parsed: Vec<(String, StrategySpec)> = parse_json_err("candidates", candidates_json)?;
        let u = self.inner.clone();
        let out = py
            .detach(move || {
                let refs: Vec<(&str, StrategySpec)> = parsed
                    .iter()
                    .map(|(lbl, sp)| (lbl.as_str(), sp.clone()))
                    .collect();
                u.compare(&refs)
            })
            .map_err(to_py_err)?;
        Ok(PyStrategyComparison { inner: out })
    }

    fn walk_forward(
        &self,
        py: Python<'_>,
        mode_json: &str,
        candidates_json: &str,
    ) -> PyResult<PyWalkForwardRun> {
        let mode: ValidationSplitMode = parse_json_err("validation_mode", mode_json)?;
        let parsed: Vec<(String, StrategySpec)> = parse_json_err("candidates", candidates_json)?;
        let u = self.inner.clone();
        let out = py
            .detach(move || {
                let refs: Vec<(&str, StrategySpec)> = parsed
                    .iter()
                    .map(|(lbl, sp)| (lbl.as_str(), sp.clone()))
                    .collect();
                u.walk_forward(mode, &refs)
            })
            .map_err(to_py_err)?;
        Ok(PyWalkForwardRun { inner: out })
    }
}

/// Completed post-trade Transaction Cost Analysis (`TCA`) output.
#[pyclass(name = "NativeTcaRun")]
#[derive(Clone)]
struct PyTcaRun {
    inner: TcaRun,
}

#[pymethods]
impl PyTcaRun {
    #[getter]
    fn total_shortfall_bps(&self) -> f64 {
        self.inner.shortfall.total_shortfall_bps
    }

    #[getter]
    fn total_shortfall_cash(&self) -> f64 {
        self.inner.shortfall.total_shortfall_cash
    }

    fn shortfall_json(&self) -> PyResult<String> {
        to_json_err(&self.inner.shortfall)
    }

    fn venue_scorecards_json(&self) -> PyResult<String> {
        to_json_err(&self.inner.venue_scorecards)
    }

    fn report(&self) -> PyResult<PyReport> {
        PyReport::from_core(&self.inner.report)
    }

    fn text(&self) -> String {
        self.inner.to_text()
    }

    fn to_html(&self) -> String {
        self.inner.to_html()
    }
}

#[pyfunction]
fn version() -> &'static str {
    core_version()
}

#[pyfunction]
fn dataset_file(name: &str) -> PyResult<&'static str> {
    datasets::file(name).map_err(to_py_err)
}

#[pyfunction]
fn dataset_execution_mandate_json() -> PyResult<String> {
    let m = datasets::execution_mandate().map_err(to_py_err)?;
    to_json_err(&m)
}

#[pyfunction]
fn dataset_sample_tca(py: Python<'_>) -> PyResult<PyTcaRun> {
    let inner = py.detach(datasets::sample_fills_tca).map_err(to_py_err)?;
    Ok(PyTcaRun { inner })
}

#[pyfunction]
#[pyo3(signature = (csv_text, target_qty=None, benchmarks=None))]
fn evaluate_fills_tca_csv(
    py: Python<'_>,
    csv_text: &str,
    target_qty: Option<f64>,
    benchmarks: Option<(f64, f64, f64)>,
) -> PyResult<PyTcaRun> {
    let inner = py
        .detach(|| {
            let mut tca = Tca::from_fills_csv(csv_text)?;
            if let Some(q) = target_qty {
                tca = tca.target_qty(q);
            }
            if let Some((dec, arr, cls)) = benchmarks {
                tca = tca.benchmarks(dec, arr, cls);
            }
            tca.build()
        })
        .map_err(to_py_err)?;
    Ok(PyTcaRun { inner })
}

#[pyfunction]
fn evaluate_tca_json(py: Python<'_>, request_json: &str) -> PyResult<String> {
    py.detach(|| core_evaluate_tca_json(request_json))
        .map_err(to_py_err)
}

#[pyfunction]
fn solve_basket_execution(
    py: Python<'_>,
    symbols: Vec<String>,
    spec_json: &str,
) -> PyResult<PyBasketExecutionRun> {
    let spec: MultiAssetAcSpec = parse_json_err("basket_spec", spec_json)?;
    let inner = py
        .detach(move || {
            let refs: Vec<&str> = symbols.iter().map(String::as_str).collect();
            OrderMandate::solve_basket(&refs, &spec)
        })
        .map_err(to_py_err)?;
    Ok(PyBasketExecutionRun { inner })
}

#[pyfunction]
fn almgren_chriss_schedule(
    py: Python<'_>,
    initial_qty: f64,
    horizon_sec: f64,
    steps: usize,
    volatility: f64,
    temp_impact_eta: f64,
    risk_aversion: f64,
) -> PyResult<Vec<f64>> {
    py.detach(|| {
        almgren_chriss_inventory_schedule(
            initial_qty,
            horizon_sec,
            steps,
            volatility,
            temp_impact_eta,
            risk_aversion,
        )
    })
    .map_err(to_py_err)
}

#[pyfunction]
#[pyo3(signature = (n_periods, n_assets, series, ar_diff_lags=1))]
fn fit_johansen_json(
    py: Python<'_>,
    n_periods: usize,
    n_assets: usize,
    series: Vec<f64>,
    ar_diff_lags: usize,
) -> PyResult<String> {
    let res = py
        .detach(move || fit_johansen_cointegration(n_periods, n_assets, &series, ar_diff_lags))
        .map_err(to_py_err)?;
    to_json_err(&res)
}

#[pyfunction]
fn fit_hawkes_json(py: Python<'_>, timestamps_ns: Vec<u64>) -> PyResult<String> {
    let res = py
        .detach(move || {
            let nanos: Vec<UnixNanos> = timestamps_ns.into_iter().map(UnixNanos).collect();
            fit_hawkes_mle(&nanos)
        })
        .map_err(to_py_err)?;
    to_json_err(&res)
}

#[pyfunction]
fn american_option_baw(
    is_call: bool,
    spot: f64,
    strike: f64,
    time_to_expiry_years: f64,
    vol: f64,
    rate: f64,
    dividend_yield: f64,
) -> f64 {
    let right = if is_call {
        OptionRight::Call
    } else {
        OptionRight::Put
    };
    american_baw_price(
        right,
        spot,
        strike,
        time_to_expiry_years,
        vol,
        rate,
        dividend_yield,
    )
}

#[pyfunction]
fn calibrate_svi_smile_vols(
    forward_ticks: f64,
    time_to_expiry_years: f64,
    strike_vol_quotes: Vec<(f64, f64)>,
    eval_strikes: Vec<f64>,
) -> PyResult<Vec<f64>> {
    let sym = SymbolId::new("OPT").map_err(to_py_err)?;
    let svi = SviSmileSurface::calibrate_from_chain(
        forward_ticks,
        UnixNanos(0),
        time_to_expiry_years,
        &strike_vol_quotes,
    )
    .map_err(to_py_err)?;
    let exp_ns = UnixNanos((time_to_expiry_years * 365.25 * 86_400.0 * 1e9) as u64);
    Ok(eval_strikes
        .into_iter()
        .map(|k| {
            svi.implied_vol(sym, PriceTicks(k as i64), exp_ns, OptionRight::Call)
                .unwrap_or(0.0)
        })
        .collect())
}

#[pyfunction]
#[pyo3(signature = (returns, periods_per_year=252.0, risk_free_per_period=0.0))]
fn portfolio_risk_metrics_json(
    py: Python<'_>,
    returns: Vec<f64>,
    periods_per_year: f64,
    risk_free_per_period: f64,
) -> PyResult<String> {
    let res = py
        .detach(move || {
            PortfolioRiskMetrics::from_returns(&returns, periods_per_year, risk_free_per_period)
        })
        .map_err(to_py_err)?;
    to_json_err(&res)
}

#[pyfunction]
fn render_tearsheet(py: Python<'_>, summary_json: &str) -> PyResult<PyReport> {
    let (blotter_text, html_body) = py
        .detach(|| render_tearsheet_from_json(summary_json, ReportTheme::Auto))
        .map_err(to_py_err)?;
    Ok(PyReport {
        blotter_text,
        html_body,
        report_json: summary_json.to_owned(),
    })
}

#[pyfunction]
fn list_strategy_templates_json() -> PyResult<String> {
    let tpls = canonical_strategy_templates();
    to_json_err(&tpls)
}

#[pyfunction]
#[pyo3(signature = (initial_spot, fee_whole_bps, price_lower, price_upper, liquidity, hedge_band_token0, signed_swaps))]
fn simulate_concentrated_amm_json(
    py: Python<'_>,
    initial_spot: f64,
    fee_whole_bps: i32,
    price_lower: f64,
    price_upper: f64,
    liquidity: f64,
    hedge_band_token0: f64,
    signed_swaps: Vec<f64>,
) -> PyResult<String> {
    let sim = py
        .detach(move || {
            core_simulate_concentrated_amm(
                initial_spot,
                fee_whole_bps,
                price_lower,
                price_upper,
                liquidity,
                hedge_band_token0,
                &signed_swaps,
            )
        })
        .map_err(to_py_err)?;
    to_json_err(&sim)
}

#[pyclass(name = "BarEvent")]
#[derive(Clone)]
struct PyBarEvent {
    #[pyo3(get)]
    symbol: String,
    #[pyo3(get)]
    open_ns: u64,
    #[pyo3(get)]
    close_ns: u64,
    #[pyo3(get)]
    open: f64,
    #[pyo3(get)]
    high: f64,
    #[pyo3(get)]
    low: f64,
    #[pyo3(get)]
    close: f64,
    #[pyo3(get)]
    volume: i64,
}

#[pyclass(name = "MftContext")]
struct PyMftContext {
    price_scale: f64,
    now_ns: u64,
    cash_balance: f64,
    positions: std::collections::BTreeMap<String, i64>,
    emitted: Vec<OrderCommand>,
}

#[pymethods]
impl PyMftContext {
    #[getter]
    fn now_ns(&self) -> u64 {
        self.now_ns
    }

    #[getter]
    fn cash_balance(&self) -> f64 {
        self.cash_balance
    }

    fn position_lots(&self, symbol: &str) -> i64 {
        self.positions.get(symbol).copied().unwrap_or(0)
    }

    fn buy_market(&mut self, symbol: &str, qty: i64) -> PyResult<()> {
        let sym = SymbolId::new(symbol).map_err(to_py_err)?;
        if qty > 0 {
            self.emitted.push(OrderCommand::Submit {
                venue: VenueId(1),
                symbol: sym,
                side: Side::Buy,
                order_type: OrderType::Market,
                qty: LotQty(qty),
                tif: TimeInForce::Ioc,
                flags: OrderFlags::default(),
            });
        }
        Ok(())
    }

    fn sell_market(&mut self, symbol: &str, qty: i64) -> PyResult<()> {
        let sym = SymbolId::new(symbol).map_err(to_py_err)?;
        if qty > 0 {
            self.emitted.push(OrderCommand::Submit {
                venue: VenueId(1),
                symbol: sym,
                side: Side::Sell,
                order_type: OrderType::Market,
                qty: LotQty(qty),
                tif: TimeInForce::Ioc,
                flags: OrderFlags::default(),
            });
        }
        Ok(())
    }

    fn buy_limit(&mut self, symbol: &str, price: f64, qty: i64) -> PyResult<()> {
        let sym = SymbolId::new(symbol).map_err(to_py_err)?;
        if qty > 0 && price.is_finite() && price > 0.0 {
            let ticks = (price * self.price_scale).round() as i64;
            self.emitted.push(OrderCommand::Submit {
                venue: VenueId(1),
                symbol: sym,
                side: Side::Buy,
                order_type: OrderType::Limit {
                    limit_price: PriceTicks(ticks.max(1)),
                },
                qty: LotQty(qty),
                tif: TimeInForce::Gtc,
                flags: OrderFlags::default(),
            });
        }
        Ok(())
    }

    fn sell_limit(&mut self, symbol: &str, price: f64, qty: i64) -> PyResult<()> {
        let sym = SymbolId::new(symbol).map_err(to_py_err)?;
        if qty > 0 && price.is_finite() && price > 0.0 {
            let ticks = (price * self.price_scale).round() as i64;
            self.emitted.push(OrderCommand::Submit {
                venue: VenueId(1),
                symbol: sym,
                side: Side::Sell,
                order_type: OrderType::Limit {
                    limit_price: PriceTicks(ticks.max(1)),
                },
                qty: LotQty(qty),
                tif: TimeInForce::Gtc,
                flags: OrderFlags::default(),
            });
        }
        Ok(())
    }

    fn submit_bracket(
        &mut self,
        symbol: &str,
        side: &str,
        take_profit: f64,
        stop_loss: f64,
        qty: i64,
    ) -> PyResult<()> {
        let sym = SymbolId::new(symbol).map_err(to_py_err)?;
        let entry_side = if side.eq_ignore_ascii_case("sell") {
            Side::Sell
        } else {
            Side::Buy
        };
        if qty > 0 {
            self.emitted.push(OrderCommand::SubmitBracket {
                venue: VenueId(1),
                symbol: sym,
                entry_side,
                entry_limit_price: None,
                take_profit_price: PriceTicks(
                    ((take_profit * self.price_scale).round() as i64).max(1),
                ),
                stop_loss_price: PriceTicks(((stop_loss * self.price_scale).round() as i64).max(1)),
                qty: LotQty(qty),
            });
        }
        Ok(())
    }

    fn cancel_all(&mut self, symbol: Option<&str>) -> PyResult<()> {
        let sym = match symbol {
            Some(s) => Some(SymbolId::new(s).map_err(to_py_err)?),
            None => None,
        };
        self.emitted.push(OrderCommand::CancelAll { symbol: sym });
        Ok(())
    }
}

struct PyMftStrategyAdapter<'py> {
    py: Python<'py>,
    handler: Bound<'py, PyAny>,
    price_scale: f64,
    known_symbols: Vec<SymbolId>,
    callback_err: Option<PyErr>,
}

impl EngineStrategy for PyMftStrategyAdapter<'_> {
    fn on_start<C: StrategyContext>(&mut self, ctx: &mut C) {
        if self.callback_err.is_none()
            && self.handler.hasattr("on_start").unwrap_or(false)
            && let Ok(py_ctx) = Py::new(
                self.py,
                PyMftContext {
                    price_scale: self.price_scale,
                    now_ns: ctx.now_ns().0,
                    cash_balance: ctx.cash_balance(),
                    positions: std::collections::BTreeMap::new(),
                    emitted: Vec::new(),
                },
            )
        {
            if let Err(e) = self
                .handler
                .call_method1("on_start", (py_ctx.bind(self.py),))
            {
                self.callback_err = Some(e);
                return;
            }
            let cmds = std::mem::take(&mut py_ctx.borrow_mut(self.py).emitted);
            for c in cmds {
                ctx.submit_command(c);
            }
        }
    }

    fn on_bar<C: StrategyContext>(&mut self, ctx: &mut C, bar: &::stratyx::data::Bar) {
        if self.callback_err.is_some() {
            return;
        }
        let ps = self.price_scale.max(1e-9);
        let mut pos_map = std::collections::BTreeMap::new();
        for &s in &self.known_symbols {
            pos_map.insert(s.to_string(), ctx.position_lots(s).0);
        }
        let py_bar = PyBarEvent {
            symbol: bar.symbol.to_string(),
            open_ns: bar.open_ns.0,
            close_ns: bar.close_ns.0,
            open: (bar.open.0 as f64) / ps,
            high: (bar.high.0 as f64) / ps,
            low: (bar.low.0 as f64) / ps,
            close: (bar.close.0 as f64) / ps,
            volume: bar.volume.0,
        };
        let py_ctx = match Py::new(
            self.py,
            PyMftContext {
                price_scale: self.price_scale,
                now_ns: ctx.now_ns().0,
                cash_balance: ctx.cash_balance(),
                positions: pos_map,
                emitted: Vec::new(),
            },
        ) {
            Ok(c) => c,
            Err(e) => {
                self.callback_err = Some(e);
                return;
            }
        };
        let res = if self.handler.hasattr("on_bar").unwrap_or(false) {
            self.handler
                .call_method1("on_bar", (py_ctx.bind(self.py), py_bar))
        } else {
            self.handler.call1((py_ctx.bind(self.py), py_bar))
        };
        if let Err(e) = res {
            self.callback_err = Some(e);
            return;
        }
        let cmds = std::mem::take(&mut py_ctx.borrow_mut(self.py).emitted);
        for c in cmds {
            ctx.submit_command(c);
        }
    }
}

#[pyfunction]
#[pyo3(signature = (bars_csv, handler, initial_cash=1_000_000.0, price_scale=100.0))]
fn run_mft_bars_backtest_json(
    py: Python<'_>,
    bars_csv: &str,
    handler: Bound<'_, PyAny>,
    initial_cash: f64,
    price_scale: f64,
) -> PyResult<String> {
    let bars = ::stratyx::data::parse_bars_csv(bars_csv, price_scale).map_err(to_py_err)?;
    let mut syms = Vec::new();
    for b in &bars {
        if !syms.contains(&b.symbol) {
            syms.push(b.symbol);
        }
    }
    let cfg = MftSimulationConfig {
        initial_cash,
        ..MftSimulationConfig::default()
    };
    let sim = MultiAssetEventSimulator::new(cfg, 2).map_err(to_py_err)?;
    let mut strat = PyMftStrategyAdapter {
        py,
        handler,
        price_scale,
        known_symbols: syms,
        callback_err: None,
    };
    let out = sim.run(&mut strat, &bars, &[], &[]).map_err(to_py_err)?;
    if let Some(err) = strat.callback_err {
        return Err(err);
    }
    to_json_err(&out)
}

#[pyclass(name = "Bbo")]
#[derive(Clone)]
struct PyBbo {
    #[pyo3(get)]
    bid: f64,
    #[pyo3(get)]
    ask: f64,
    #[pyo3(get)]
    mid: f64,
    #[pyo3(get)]
    microprice: f64,
    #[pyo3(get)]
    bid_ticks: i64,
    #[pyo3(get)]
    ask_ticks: i64,
    #[pyo3(get)]
    spread_ticks: i64,
    #[pyo3(get)]
    bid_qty: i64,
    #[pyo3(get)]
    ask_qty: i64,
    #[pyo3(get)]
    imbalance: f64,
    #[pyo3(get)]
    timestamp_ns: u64,
}

#[pyclass(name = "ReplayContext")]
struct PyReplayContext {
    symbol: SymbolId,
    price_scale: f64,
    now_ns: u64,
    inventory_lots: i64,
    emitted: Vec<OrderCommand>,
}

#[pymethods]
impl PyReplayContext {
    #[getter]
    fn now_ns(&self) -> u64 {
        self.now_ns
    }

    #[getter]
    fn inventory_lots(&self) -> i64 {
        self.inventory_lots
    }

    #[pyo3(signature = (price, qty, *, post_only=false, post_only_slide=false, ioc=false))]
    fn buy_limit(
        &mut self,
        price: f64,
        qty: i64,
        post_only: bool,
        post_only_slide: bool,
        ioc: bool,
    ) {
        self.push_limit(Side::Buy, price, qty, post_only, post_only_slide, ioc);
    }

    #[pyo3(signature = (price, qty, *, post_only=false, post_only_slide=false, ioc=false))]
    fn sell_limit(
        &mut self,
        price: f64,
        qty: i64,
        post_only: bool,
        post_only_slide: bool,
        ioc: bool,
    ) {
        self.push_limit(Side::Sell, price, qty, post_only, post_only_slide, ioc);
    }

    fn buy_market(&mut self, qty: i64) {
        self.push_market(Side::Buy, qty);
    }

    fn sell_market(&mut self, qty: i64) {
        self.push_market(Side::Sell, qty);
    }

    fn cancel(&mut self, client_order_id: u64) {
        self.emitted.push(OrderCommand::Cancel {
            client_order_id: ClientOrderId(client_order_id),
        });
    }

    fn cancel_all(&mut self) {
        self.emitted.push(OrderCommand::CancelAll {
            symbol: Some(self.symbol),
        });
    }
}

impl PyReplayContext {
    fn push_limit(
        &mut self,
        side: Side,
        price: f64,
        qty: i64,
        post_only: bool,
        post_only_slide: bool,
        ioc: bool,
    ) {
        if qty <= 0 || !price.is_finite() || price <= 0.0 {
            return;
        }
        let ticks = (price * self.price_scale).round() as i64;
        self.emitted.push(OrderCommand::Submit {
            venue: VenueId(1),
            symbol: self.symbol,
            side,
            order_type: OrderType::Limit {
                limit_price: PriceTicks(ticks.max(1)),
            },
            qty: LotQty(qty),
            tif: if ioc {
                TimeInForce::Ioc
            } else {
                TimeInForce::Gtc
            },
            flags: OrderFlags {
                post_only,
                post_only_slide,
                display_qty: None,
            },
        });
    }

    fn push_market(&mut self, side: Side, qty: i64) {
        if qty <= 0 {
            return;
        }
        self.emitted.push(OrderCommand::Submit {
            venue: VenueId(1),
            symbol: self.symbol,
            side,
            order_type: OrderType::Market,
            qty: LotQty(qty),
            tif: TimeInForce::Ioc,
            flags: OrderFlags::default(),
        });
    }
}

struct PyCallbackStrategy<'py> {
    py: Python<'py>,
    handler: Bound<'py, PyAny>,
    symbol: SymbolId,
    price_scale: f64,
    inventory_lots: i64,
    order_sides: Vec<Side>,
    callback_err: Option<PyErr>,
}

impl EngineStrategy for PyCallbackStrategy<'_> {
    fn on_book_top<C: StrategyContext>(&mut self, ctx: &mut C, _symbol: SymbolId, bbo: TopOfBook) {
        if self.callback_err.is_some() {
            return;
        }
        let ps = self.price_scale.max(1e-9);
        let py_bbo = PyBbo {
            bid: (bbo.bid.price.0 as f64) / ps,
            ask: (bbo.ask.price.0 as f64) / ps,
            mid: bbo.mid_ticks() / ps,
            microprice: bbo.microprice_ticks() / ps,
            bid_ticks: bbo.bid.price.0,
            ask_ticks: bbo.ask.price.0,
            spread_ticks: bbo.spread_ticks(),
            bid_qty: bbo.bid.total_qty.0,
            ask_qty: bbo.ask.total_qty.0,
            imbalance: bbo.queue_imbalance(),
            timestamp_ns: ctx.now_ns().0,
        };
        let py_ctx = match Py::new(
            self.py,
            PyReplayContext {
                symbol: self.symbol,
                price_scale: self.price_scale,
                now_ns: ctx.now_ns().0,
                inventory_lots: self.inventory_lots,
                emitted: Vec::new(),
            },
        ) {
            Ok(c) => c,
            Err(e) => {
                self.callback_err = Some(e);
                return;
            }
        };

        let call_res = if self.handler.hasattr("on_book_top").unwrap_or(false) {
            self.handler
                .call_method1("on_book_top", (py_ctx.bind(self.py), py_bbo))
        } else {
            self.handler.call1((py_ctx.bind(self.py), py_bbo))
        };
        if let Err(e) = call_res {
            self.callback_err = Some(e);
            return;
        }

        let cmds = std::mem::take(&mut py_ctx.borrow_mut(self.py).emitted);
        for cmd in cmds {
            if let OrderCommand::Submit { side, .. } = cmd {
                self.order_sides.push(side);
            }
            ctx.submit_command(cmd);
        }
    }

    fn on_fill<C: StrategyContext>(
        &mut self,
        _ctx: &mut C,
        client_order_id: ClientOrderId,
        fill_price: PriceTicks,
        fill_qty: LotQty,
    ) {
        let side = self
            .order_sides
            .get((client_order_id.0.saturating_sub(1)) as usize)
            .copied()
            .unwrap_or(Side::Buy);
        self.inventory_lots += side.sign() * fill_qty.0;

        if self.callback_err.is_none() && self.handler.hasattr("on_fill").unwrap_or(false) {
            let side_str = if side == Side::Buy { "Buy" } else { "Sell" };
            let px = (fill_price.0 as f64) / self.price_scale.max(1e-9);
            if let Err(e) = self
                .handler
                .call_method1("on_fill", (client_order_id.0, side_str, px, fill_qty.0))
            {
                self.callback_err = Some(e);
            }
        }
    }
}

#[pymodule]
fn stratyx(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<PyBbo>()?;
    m.add_class::<PyBarEvent>()?;
    m.add_class::<PyMftContext>()?;
    m.add_class::<PyReplayContext>()?;
    m.add_class::<PyReport>()?;
    m.add_class::<PyFeed>()?;
    m.add_class::<PyReplayRun>()?;
    m.add_class::<PyExecutionComparison>()?;
    m.add_class::<PyBasketExecutionRun>()?;
    m.add_class::<PyUniverse>()?;
    m.add_class::<PyBacktestRun>()?;
    m.add_class::<PyStrategyComparison>()?;
    m.add_class::<PyWalkForwardRun>()?;
    m.add_class::<PyTcaRun>()?;
    m.add_function(wrap_pyfunction!(version, m)?)?;
    m.add_function(wrap_pyfunction!(dataset_file, m)?)?;
    m.add_function(wrap_pyfunction!(dataset_execution_mandate_json, m)?)?;
    m.add_function(wrap_pyfunction!(dataset_sample_tca, m)?)?;
    m.add_function(wrap_pyfunction!(evaluate_fills_tca_csv, m)?)?;
    m.add_function(wrap_pyfunction!(evaluate_tca_json, m)?)?;
    m.add_function(wrap_pyfunction!(solve_basket_execution, m)?)?;
    m.add_function(wrap_pyfunction!(almgren_chriss_schedule, m)?)?;
    m.add_function(wrap_pyfunction!(fit_johansen_json, m)?)?;
    m.add_function(wrap_pyfunction!(fit_hawkes_json, m)?)?;
    m.add_function(wrap_pyfunction!(american_option_baw, m)?)?;
    m.add_function(wrap_pyfunction!(calibrate_svi_smile_vols, m)?)?;
    m.add_function(wrap_pyfunction!(portfolio_risk_metrics_json, m)?)?;
    m.add_function(wrap_pyfunction!(render_tearsheet, m)?)?;
    m.add_function(wrap_pyfunction!(list_strategy_templates_json, m)?)?;
    m.add_function(wrap_pyfunction!(simulate_concentrated_amm_json, m)?)?;
    m.add_function(wrap_pyfunction!(run_mft_bars_backtest_json, m)?)?;
    script_py::register_script_classes(m)?;
    Ok(())
}
