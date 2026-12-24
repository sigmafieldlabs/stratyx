//! PyO3 bridge executing Python `Strategy` (`initialize` + `on_data`) scripts directly inside
//! Rust's [`stratyx::script::Runner::backtest`] for 100% cross-language numerical & tearsheet parity.

use ::stratyx::{
    Error as StrxError,
    script::{
        AccountType, Atr, BboQuote, Bollinger, CoarseAsset, Covariance, DataSlice, Ema, Execution,
        ExecutionModel, FineFundamental, HistoricalBarRecord, KalmanSpread, MlModelHandle,
        MlModelSpec, Ofi, Optimizer, QueueModel, Resolution, RiskLimits, RollingVol, Rsi, Runner,
        SetupContext, Sma, StrategyScript, SviSurface, SymbolHandle, TradeContext, Vpin,
        compute_script_portfolio_weights,
    },
};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::{PyAny, PyDict, PyList, PyTuple};

use crate::{PyReport, to_json_err, to_py_err};

#[pyclass(name = "NativeSymbolHandle", frozen)]
#[derive(Clone)]
pub(crate) struct PySymbolHandle {
    pub(crate) handle: SymbolHandle,
    #[pyo3(get)]
    pub(crate) symbol: String,
}

#[pymethods]
impl PySymbolHandle {
    fn __repr__(&self) -> String {
        format!("SymbolHandle({:?})", self.symbol)
    }

    fn __hash__(&self) -> u64 {
        self.handle.0 as u64
    }

    fn __eq__(&self, other: &Bound<'_, PyAny>) -> bool {
        if let Ok(h) = other.extract::<PyRef<'_, Self>>() {
            return self.handle == h.handle;
        }
        if let Ok(s) = other.extract::<String>() {
            return self.symbol == s;
        }
        false
    }
}

#[pyclass(name = "NativeCoarseAsset", frozen)]
#[derive(Clone)]
pub(crate) struct PyCoarseAsset {
    #[pyo3(get)]
    symbol: String,
    #[pyo3(get)]
    price: f64,
    #[pyo3(get)]
    dollar_volume: f64,
    #[pyo3(get)]
    has_fundamentals: bool,
}

#[pyclass(name = "NativeFineFundamental", frozen)]
#[derive(Clone)]
pub(crate) struct PyFineFundamental {
    #[pyo3(get)]
    symbol: String,
    #[pyo3(get)]
    eps: f64,
    #[pyo3(get)]
    pe_ratio: f64,
    #[pyo3(get)]
    roe: f64,
    #[pyo3(get)]
    eps_growth_yoy: f64,
    #[pyo3(get)]
    market_cap_usd: f64,
    #[pyo3(get)]
    dividend_yield: f64,
}

impl From<&FineFundamental> for PyFineFundamental {
    fn from(f: &FineFundamental) -> Self {
        Self {
            symbol: f.symbol.clone(),
            eps: f.eps,
            pe_ratio: f.pe_ratio,
            roe: f.roe,
            eps_growth_yoy: f.eps_growth_yoy,
            market_cap_usd: f.market_cap_usd,
            dividend_yield: f.dividend_yield,
        }
    }
}

#[pyclass(name = "NativeBboQuote", frozen)]
#[derive(Clone)]
pub(crate) struct PyBboQuote {
    #[pyo3(get)]
    bid: f64,
    #[pyo3(get)]
    ask: f64,
    #[pyo3(get)]
    mid: f64,
    #[pyo3(get)]
    microprice: f64,
    #[pyo3(get)]
    bid_qty: i64,
    #[pyo3(get)]
    ask_qty: i64,
    #[pyo3(get)]
    imbalance: f64,
    #[pyo3(get)]
    spread_bps: f64,
}

impl From<BboQuote> for PyBboQuote {
    fn from(b: BboQuote) -> Self {
        Self {
            bid: b.bid,
            ask: b.ask,
            mid: b.mid,
            microprice: b.microprice,
            bid_qty: b.bid_qty,
            ask_qty: b.ask_qty,
            imbalance: b.imbalance,
            spread_bps: b.spread_bps,
        }
    }
}

#[pyclass(name = "NativeBarRecord", frozen)]
#[derive(Clone)]
pub(crate) struct PyBarRecord {
    #[pyo3(get)]
    symbol: String,
    #[pyo3(get)]
    timestamp_ns: u64,
    #[pyo3(get)]
    open: f64,
    #[pyo3(get)]
    high: f64,
    #[pyo3(get)]
    low: f64,
    #[pyo3(get)]
    close: f64,
    #[pyo3(get)]
    volume: f64,
}

impl From<&HistoricalBarRecord> for PyBarRecord {
    fn from(b: &HistoricalBarRecord) -> Self {
        Self {
            symbol: b.symbol.clone(),
            timestamp_ns: b.timestamp_ns,
            open: b.open,
            high: b.high,
            low: b.low,
            close: b.close,
            volume: b.volume,
        }
    }
}

enum ScalarKind {
    Ema(Ema),
    Sma(Sma),
    Rsi(Rsi),
    Atr(Atr),
    RollingVol(RollingVol),
    Ofi(Ofi),
    Vpin(Vpin),
}

#[pyclass(name = "NativeScalarIndicator", unsendable)]
pub(crate) struct PyScalarIndicator {
    inner: ScalarKind,
}

#[pymethods]
impl PyScalarIndicator {
    #[getter]
    fn is_ready(&self) -> bool {
        match &self.inner {
            ScalarKind::Ema(x) => x.is_ready(),
            ScalarKind::Sma(x) => x.is_ready(),
            ScalarKind::Rsi(x) => x.is_ready(),
            ScalarKind::Atr(x) => x.is_ready(),
            ScalarKind::RollingVol(x) => x.is_ready(),
            ScalarKind::Ofi(x) => x.is_ready(),
            ScalarKind::Vpin(x) => x.is_ready(),
        }
    }

    #[getter]
    fn value(&self) -> f64 {
        match &self.inner {
            ScalarKind::Ema(x) => x.value(),
            ScalarKind::Sma(x) => x.value(),
            ScalarKind::Rsi(x) => x.value(),
            ScalarKind::Atr(x) => x.value(),
            ScalarKind::RollingVol(x) => x.value(),
            ScalarKind::Ofi(x) => x.value(),
            ScalarKind::Vpin(x) => x.value(),
        }
    }
}

#[pyclass(name = "NativeBollingerIndicator", unsendable)]
pub(crate) struct PyBollingerIndicator {
    inner: Bollinger,
}

#[pymethods]
impl PyBollingerIndicator {
    #[getter]
    fn is_ready(&self) -> bool {
        self.inner.is_ready()
    }
    #[getter]
    fn upper(&self) -> f64 {
        self.inner.upper()
    }
    #[getter]
    fn middle(&self) -> f64 {
        self.inner.middle()
    }
    #[getter]
    fn lower(&self) -> f64 {
        self.inner.lower()
    }
    #[getter]
    fn percent_b(&self) -> f64 {
        self.inner.percent_b()
    }
}

#[pyclass(name = "NativeKalmanSpreadIndicator", unsendable)]
pub(crate) struct PyKalmanSpreadIndicator {
    inner: KalmanSpread,
}

#[pymethods]
impl PyKalmanSpreadIndicator {
    #[getter]
    fn is_ready(&self) -> bool {
        self.inner.is_ready()
    }
    #[getter]
    fn hedge_ratio(&self) -> f64 {
        self.inner.hedge_ratio()
    }
    #[getter]
    fn spread(&self) -> f64 {
        self.inner.spread()
    }
    #[getter]
    fn z_score(&self) -> f64 {
        self.inner.z_score()
    }
}

#[pyclass(name = "NativeSviSurfaceIndicator", unsendable)]
pub(crate) struct PySviSurfaceIndicator {
    inner: SviSurface,
}

#[pymethods]
impl PySviSurfaceIndicator {
    #[getter]
    fn is_ready(&self) -> bool {
        self.inner.is_ready()
    }
    #[getter]
    fn atm_vol(&self) -> f64 {
        self.inner.atm_vol()
    }
    #[getter]
    fn skew_rho(&self) -> f64 {
        self.inner.skew_rho()
    }
    #[getter]
    fn mispricing_bps(&self) -> f64 {
        self.inner.mispricing_bps()
    }
    #[getter]
    fn net_delta_per_lot(&self) -> f64 {
        self.inner.net_delta_per_lot()
    }
}

#[pyclass(name = "NativeMlModelIndicator", unsendable)]
pub(crate) struct PyMlModelIndicator {
    inner: MlModelHandle,
}

#[pymethods]
impl PyMlModelIndicator {
    #[getter]
    fn is_ready(&self) -> bool {
        self.inner.is_ready()
    }

    fn predict_bps(&self, _data: Option<&Bound<'_, PyAny>>) -> f64 {
        // `MlModelHandle::predict_bps` reads from its internal cell updated causally before `on_data`.
        // We keep `_data` accepted to match `stratyx.pyi` (`self.ml.predict_bps(data)`).
        self.inner_pred_bps()
    }

    #[getter]
    fn confidence(&self) -> f64 {
        self.inner.confidence()
    }
}

impl PyMlModelIndicator {
    fn inner_pred_bps(&self) -> f64 {
        // Dummy empty DataSlice is never dereferenced by `MlModelHandle::predict_bps`,
        // which simply returns `self.cell.get().pred_bps`. We pass a zeroed reference via helper
        // or read via a small method if needed. Let's check: `predict_bps` takes `&DataSlice`.
        // Wait — we receive `data` as `&PyDataSlice` when called! Let's read `pred_bps` stored on `PyDataSlice` or expose ` MlModelHandle::current_pred_bps(&self)`!
        self.inner.current_prediction_bps()
    }
}

fn parse_resolution(obj: &Bound<'_, PyAny>) -> Resolution {
    if let Ok(tup) = obj.cast::<PyTuple>()
        && tup.len() >= 2
        && let Ok(tag) = tup.get_item(0).and_then(|v| v.extract::<String>())
    {
        let n = tup
            .get_item(1)
            .and_then(|v| v.extract::<i64>())
            .unwrap_or(1);
        return match tag.as_str() {
            "TickL3" => Resolution::TickL3,
            "Second" => Resolution::Second,
            "Minute" => Resolution::Minute,
            "Hour" => Resolution::Hour,
            "Monthly" => Resolution::Monthly,
            "Tick" => Resolution::Tick(n.max(1) as u32),
            "Volume" => Resolution::Volume(n.max(1)),
            "Dollar" => Resolution::Dollar(n.max(1) as u64),
            "DollarImbalance" => Resolution::DollarImbalance(n.max(1) as u64),
            "VolumeImbalance" => Resolution::VolumeImbalance(n.max(1)),
            _ => Resolution::Daily,
        };
    }
    if let Ok(s) = obj.extract::<String>() {
        return match s.as_str() {
            "TickL3" => Resolution::TickL3,
            "Second" => Resolution::Second,
            "Minute" => Resolution::Minute,
            "Hour" => Resolution::Hour,
            "Monthly" => Resolution::Monthly,
            _ => Resolution::Daily,
        };
    }
    if let Ok(v) = obj.getattr("value").and_then(|x| x.extract::<String>()) {
        return match v.as_str() {
            "TickL3" => Resolution::TickL3,
            "Second" => Resolution::Second,
            "Minute" => Resolution::Minute,
            "Hour" => Resolution::Hour,
            "Monthly" => Resolution::Monthly,
            _ => Resolution::Daily,
        };
    }
    Resolution::Daily
}

fn parse_venue_str(obj: Option<&Bound<'_, PyAny>>) -> String {
    let Some(v) = obj else {
        return String::new();
    };
    if let Ok(s) = v.extract::<String>() {
        return s;
    }
    if let Ok(val) = v.getattr("value").and_then(|x| x.extract::<String>()) {
        return val;
    }
    String::new()
}

fn parse_queue_model(obj: &Bound<'_, PyAny>) -> QueueModel {
    let s = obj
        .getattr("value")
        .and_then(|v| v.extract::<String>())
        .or_else(|_| obj.extract::<String>())
        .unwrap_or_default();
    match s.as_str() {
        "ExactL3Fifo" => QueueModel::ExactL3Fifo,
        "ProRata" => QueueModel::ProRata,
        "PessimisticTail" => QueueModel::PessimisticTail,
        _ => QueueModel::PowerLawFifo,
    }
}

fn parse_account_type(obj: &Bound<'_, PyAny>) -> AccountType {
    if let Ok(tup) = obj.cast::<PyTuple>()
        && tup.len() >= 2
        && let Ok(tag) = tup.get_item(0).and_then(|v| v.extract::<String>())
    {
        return match tag.as_str() {
            "Cash" => AccountType::Cash,
            "CrossMargin" => {
                let lev = tup
                    .get_item(1)
                    .and_then(|v| v.extract::<f64>())
                    .unwrap_or(5.0);
                AccountType::CrossMargin {
                    max_leverage: lev.max(1.0),
                }
            }
            _ => AccountType::PortfolioMargin,
        };
    }
    if let Ok(s) = obj.extract::<String>()
        && s == "Cash"
    {
        return AccountType::Cash;
    }
    AccountType::PortfolioMargin
}

fn parse_execution(obj: Option<&Bound<'_, PyAny>>, default: Execution) -> Execution {
    let Some(v) = obj else {
        return default;
    };
    let s = v
        .getattr("value")
        .and_then(|x| x.extract::<String>())
        .or_else(|_| v.extract::<String>())
        .unwrap_or_default();
    match s.as_str() {
        "Market" => Execution::Market,
        "PostOnlyPeg" => Execution::PostOnlyPeg,
        "Twap" => Execution::Twap,
        "Vwap" => Execution::Vwap,
        "AlmgrenChriss" => Execution::AlmgrenChriss,
        "ObizhaevaWang" => Execution::ObizhaevaWang,
        _ => default,
    }
}

fn parse_optimizer(obj: Option<&Bound<'_, PyAny>>) -> Optimizer {
    let Some(v) = obj else {
        return Optimizer::Hrp;
    };
    let s = v
        .getattr("value")
        .and_then(|x| x.extract::<String>())
        .or_else(|_| v.extract::<String>())
        .unwrap_or_default();
    match s.as_str() {
        "EqualWeight" => Optimizer::EqualWeight,
        "InverseVol" => Optimizer::InverseVol,
        "RiskParity" => Optimizer::RiskParity,
        "MinVariance" => Optimizer::MinVariance,
        "MaxSharpe" => Optimizer::MaxSharpe,
        _ => Optimizer::Hrp,
    }
}

fn parse_covariance(obj: Option<&Bound<'_, PyAny>>) -> Covariance {
    let Some(v) = obj else {
        return Covariance::Denoised;
    };
    let s = v
        .getattr("value")
        .and_then(|x| x.extract::<String>())
        .or_else(|_| v.extract::<String>())
        .unwrap_or_default();
    match s.as_str() {
        "Sample" => Covariance::Sample,
        "Ewma" => Covariance::Ewma,
        "LedoitWolf" => Covariance::LedoitWolf,
        _ => Covariance::Denoised,
    }
}

#[pyclass(name = "NativeSetupContext", unsendable)]
pub(crate) struct PySetupContext {
    pub(crate) inner: SetupContext,
    pub(crate) handles: Vec<PySymbolHandle>,
}

impl PySetupContext {
    fn record_handle(&mut self, handle: SymbolHandle, symbol: &str) -> PySymbolHandle {
        let clean = symbol.trim().to_ascii_uppercase();
        if let Some(existing) = self.handles.iter().find(|h| h.handle == handle) {
            return existing.clone();
        }
        let py_h = PySymbolHandle {
            handle,
            symbol: clean,
        };
        self.handles.push(py_h.clone());
        py_h
    }
}

#[pymethods]
impl PySetupContext {
    fn set_start_date(&mut self, year: i32, month: u32, day: u32) {
        self.inner.set_start_date(year, month, day);
    }

    #[pyo3(signature = (year, month, day, hour=0, minute=0, second=0))]
    fn set_start_datetime(
        &mut self,
        year: i32,
        month: u32,
        day: u32,
        hour: u32,
        minute: u32,
        second: u32,
    ) {
        self.inner
            .set_start_datetime(year, month, day, hour, minute, second);
    }

    fn set_end_date(&mut self, year: i32, month: u32, day: u32) {
        self.inner.set_end_date(year, month, day);
    }

    #[pyo3(signature = (year, month, day, hour=23, minute=59, second=59))]
    fn set_end_datetime(
        &mut self,
        year: i32,
        month: u32,
        day: u32,
        hour: u32,
        minute: u32,
        second: u32,
    ) {
        self.inner
            .set_end_datetime(year, month, day, hour, minute, second);
    }

    fn set_cash(&mut self, cash: f64) {
        self.inner.set_cash(cash);
    }

    fn set_execution_model(&mut self, model: &Bound<'_, PyAny>) {
        let account = model
            .getattr("account")
            .map(|a| parse_account_type(&a))
            .unwrap_or(AccountType::PortfolioMargin);
        let maker_bps = model
            .getattr("maker_bps")
            .and_then(|v| v.extract::<f64>())
            .unwrap_or(-0.2);
        let taker_bps = model
            .getattr("taker_bps")
            .and_then(|v| v.extract::<f64>())
            .unwrap_or(1.0);
        let latency_us = model
            .getattr("latency_us_val")
            .or_else(|_| model.getattr("_latency_us"))
            .and_then(|v| v.extract::<u64>())
            .unwrap_or(50);
        let queue_model = model
            .getattr("queue")
            .or_else(|_| model.getattr("_queue_model"))
            .map(|q| parse_queue_model(&q))
            .unwrap_or(QueueModel::PowerLawFifo);
        self.inner.set_execution_model(ExecutionModel {
            account,
            maker_bps,
            taker_bps,
            latency_us,
            queue_model,
        });
    }

    #[pyo3(signature = (max_position_pct=None, max_order_lots=5000, max_position_lots=25000, max_drawdown_pct=15.0, price_collar_bps=300.0))]
    fn set_risk_limits(
        &mut self,
        max_position_pct: Option<&Bound<'_, PyAny>>,
        max_order_lots: i64,
        max_position_lots: i64,
        max_drawdown_pct: f64,
        price_collar_bps: f64,
    ) {
        if let Some(obj) = max_position_pct
            && obj.hasattr("max_position_pct").unwrap_or(false)
        {
            let pct = obj
                .getattr("max_position_pct")
                .and_then(|v| v.extract::<f64>())
                .unwrap_or(1.0);
            let ord_l = obj
                .getattr("max_order_lots")
                .and_then(|v| v.extract::<i64>())
                .unwrap_or(5_000);
            let pos_l = obj
                .getattr("max_position_lots")
                .and_then(|v| v.extract::<i64>())
                .unwrap_or(25_000);
            let dd = obj
                .getattr("max_drawdown_pct")
                .and_then(|v| v.extract::<f64>())
                .unwrap_or(15.0);
            let col = obj
                .getattr("price_collar_bps")
                .and_then(|v| v.extract::<f64>())
                .unwrap_or(300.0);
            self.inner.set_risk_limits(RiskLimits {
                max_position_pct: pct,
                max_order_lots: ord_l,
                max_position_lots: pos_l,
                max_drawdown_pct: dd,
                price_collar_bps: col,
            });
            return;
        }
        let pct = max_position_pct
            .and_then(|v| v.extract::<f64>().ok())
            .unwrap_or(1.0);
        self.inner.set_risk_limits(RiskLimits {
            max_position_pct: pct,
            max_order_lots,
            max_position_lots,
            max_drawdown_pct,
            price_collar_bps,
        });
    }

    #[pyo3(signature = (symbol, resolution=None, venue=None))]
    fn add_equity(
        &mut self,
        symbol: &str,
        resolution: Option<&Bound<'_, PyAny>>,
        venue: Option<&Bound<'_, PyAny>>,
    ) -> PySymbolHandle {
        let res = resolution.map_or(Resolution::Daily, parse_resolution);
        let h = self.inner.add_equity(symbol, res, parse_venue_str(venue));
        self.record_handle(h, symbol)
    }

    #[pyo3(signature = (symbol, resolution=None, venue=None))]
    fn add_crypto(
        &mut self,
        symbol: &str,
        resolution: Option<&Bound<'_, PyAny>>,
        venue: Option<&Bound<'_, PyAny>>,
    ) -> PySymbolHandle {
        let res = resolution.map_or(Resolution::Hour, parse_resolution);
        let h = self.inner.add_crypto(symbol, res, parse_venue_str(venue));
        self.record_handle(h, symbol)
    }

    #[pyo3(signature = (symbol, resolution=None, venue=None))]
    fn add_future(
        &mut self,
        symbol: &str,
        resolution: Option<&Bound<'_, PyAny>>,
        venue: Option<&Bound<'_, PyAny>>,
    ) -> PySymbolHandle {
        let res = resolution.map_or(Resolution::Hour, parse_resolution);
        let h = self.inner.add_future(symbol, res, parse_venue_str(venue));
        self.record_handle(h, symbol)
    }

    #[pyo3(signature = (symbol, resolution=None, venue=None))]
    fn add_forex(
        &mut self,
        symbol: &str,
        resolution: Option<&Bound<'_, PyAny>>,
        venue: Option<&Bound<'_, PyAny>>,
    ) -> PySymbolHandle {
        let res = resolution.map_or(Resolution::Hour, parse_resolution);
        let h = self.inner.add_forex(symbol, res, parse_venue_str(venue));
        self.record_handle(h, symbol)
    }

    #[pyo3(signature = (symbol, resolution=None, venue=None))]
    fn add_option(
        &mut self,
        symbol: &str,
        resolution: Option<&Bound<'_, PyAny>>,
        venue: Option<&Bound<'_, PyAny>>,
    ) -> PySymbolHandle {
        let res = resolution.map_or(Resolution::Hour, parse_resolution);
        let h = self.inner.add_option(symbol, res, parse_venue_str(venue));
        self.record_handle(h, symbol)
    }

    #[pyo3(signature = (symbol, resolution=None, venue=None))]
    fn add_rates(
        &mut self,
        symbol: &str,
        resolution: Option<&Bound<'_, PyAny>>,
        venue: Option<&Bound<'_, PyAny>>,
    ) -> PySymbolHandle {
        let res = resolution.map_or(Resolution::Daily, parse_resolution);
        let h = self.inner.add_rates(symbol, res, parse_venue_str(venue));
        self.record_handle(h, symbol)
    }

    #[pyo3(signature = (symbol, resolution=None, venue=None))]
    fn add_credit(
        &mut self,
        symbol: &str,
        resolution: Option<&Bound<'_, PyAny>>,
        venue: Option<&Bound<'_, PyAny>>,
    ) -> PySymbolHandle {
        let res = resolution.map_or(Resolution::Daily, parse_resolution);
        let h = self.inner.add_credit(symbol, res, parse_venue_str(venue));
        self.record_handle(h, symbol)
    }

    fn add_universe(
        &mut self,
        universe_source: &Bound<'_, PyAny>,
        rebalance: &Bound<'_, PyAny>,
        coarse: Bound<'_, PyAny>,
        fine: Bound<'_, PyAny>,
    ) {
        let src = parse_venue_str(Some(universe_source));
        let reb = parse_resolution(rebalance);
        let coarse_cb = coarse.unbind();
        let fine_cb = fine.unbind();
        self.inner.add_universe(
            &src,
            reb,
            move |assets: &[CoarseAsset]| -> Vec<String> {
                Python::attach(|py| {
                    let list: Vec<PyCoarseAsset> = assets
                        .iter()
                        .map(|a| PyCoarseAsset {
                            symbol: a.symbol.clone(),
                            price: a.price,
                            dollar_volume: a.dollar_volume,
                            has_fundamentals: a.has_fundamentals,
                        })
                        .collect();
                    coarse_cb
                        .bind(py)
                        .call1((list,))
                        .and_then(|r| r.extract::<Vec<String>>())
                        .unwrap_or_default()
                })
            },
            move |funds: &[FineFundamental]| -> Vec<String> {
                Python::attach(|py| {
                    let list: Vec<PyFineFundamental> =
                        funds.iter().map(PyFineFundamental::from).collect();
                    fine_cb
                        .bind(py)
                        .call1((list,))
                        .and_then(|r| r.extract::<Vec<String>>())
                        .unwrap_or_default()
                })
            },
        );
        for (idx, sub) in self.inner.subscriptions().to_vec().iter().enumerate() {
            let _ = self.record_handle(SymbolHandle(idx), &sub.symbol);
        }
    }

    #[pyo3(signature = (symbol, period=14))]
    fn ema(&mut self, symbol: &PySymbolHandle, period: usize) -> PyScalarIndicator {
        PyScalarIndicator {
            inner: ScalarKind::Ema(self.inner.ema(symbol.handle, period)),
        }
    }

    #[pyo3(signature = (symbol, period=20))]
    fn sma(&mut self, symbol: &PySymbolHandle, period: usize) -> PyScalarIndicator {
        PyScalarIndicator {
            inner: ScalarKind::Sma(self.inner.sma(symbol.handle, period)),
        }
    }

    #[pyo3(signature = (symbol, period=14))]
    fn rsi(&mut self, symbol: &PySymbolHandle, period: usize) -> PyScalarIndicator {
        PyScalarIndicator {
            inner: ScalarKind::Rsi(self.inner.rsi(symbol.handle, period)),
        }
    }

    #[pyo3(signature = (symbol, period=14))]
    fn atr(&mut self, symbol: &PySymbolHandle, period: usize) -> PyScalarIndicator {
        PyScalarIndicator {
            inner: ScalarKind::Atr(self.inner.atr(symbol.handle, period)),
        }
    }

    #[pyo3(signature = (symbol, period=20))]
    fn rolling_vol(&mut self, symbol: &PySymbolHandle, period: usize) -> PyScalarIndicator {
        PyScalarIndicator {
            inner: ScalarKind::RollingVol(self.inner.rolling_vol(symbol.handle, period)),
        }
    }

    #[pyo3(signature = (symbol, period=20, num_std=2.0))]
    fn bollinger(
        &mut self,
        symbol: &PySymbolHandle,
        period: usize,
        num_std: f64,
    ) -> PyBollingerIndicator {
        PyBollingerIndicator {
            inner: self.inner.bollinger(symbol.handle, period, num_std),
        }
    }

    #[pyo3(signature = (symbol, window=20))]
    fn ofi(&mut self, symbol: &PySymbolHandle, window: usize) -> PyScalarIndicator {
        PyScalarIndicator {
            inner: ScalarKind::Ofi(self.inner.ofi(symbol.handle, window)),
        }
    }

    #[pyo3(signature = (symbol, buckets=30))]
    fn vpin(&mut self, symbol: &PySymbolHandle, buckets: usize) -> PyScalarIndicator {
        PyScalarIndicator {
            inner: ScalarKind::Vpin(self.inner.vpin(symbol.handle, buckets)),
        }
    }

    fn kalman_spread(
        &mut self,
        leg_a: &PySymbolHandle,
        leg_b: &PySymbolHandle,
    ) -> PyKalmanSpreadIndicator {
        PyKalmanSpreadIndicator {
            inner: self.inner.kalman_spread(leg_a.handle, leg_b.handle),
        }
    }

    fn svi_surface(&mut self, underlying: &PySymbolHandle) -> PySviSurfaceIndicator {
        PySviSurfaceIndicator {
            inner: self.inner.svi_surface(underlying.handle),
        }
    }

    fn add_ml_model(
        &mut self,
        symbol: &PySymbolHandle,
        spec: &Bound<'_, PyAny>,
    ) -> PyResult<PyMlModelIndicator> {
        let features: Vec<String> = spec
            .getattr("features")
            .and_then(|v| v.extract::<Vec<String>>())
            .map_err(|_| PyValueError::new_err("MlModelSpec must define .features"))?;
        let target_horizon_bars = spec
            .getattr("target_horizon_bars")
            .and_then(|v| v.extract::<usize>())
            .unwrap_or(5);
        let train_window_bars = spec
            .getattr("train_window_bars")
            .and_then(|v| v.extract::<usize>())
            .unwrap_or(120);
        let retrain_every_bars = spec
            .getattr("retrain_every_bars")
            .and_then(|v| v.extract::<usize>())
            .unwrap_or(25);
        let purge_embargo_bars = spec
            .getattr("purge_embargo_bars")
            .and_then(|v| v.extract::<usize>())
            .unwrap_or(5);
        let feat_refs: Vec<&str> = features.iter().map(String::as_str).collect();
        let ml_spec = MlModelSpec::walk_forward_ridge_gbdt(&feat_refs)
            .target_horizon_bars(target_horizon_bars)
            .train_window_bars(train_window_bars)
            .retrain_every_bars(retrain_every_bars)
            .purge_embargo_bars(purge_embargo_bars);
        Ok(PyMlModelIndicator {
            inner: self.inner.add_ml_model(symbol.handle, ml_spec),
        })
    }
}

#[pyclass(name = "NativeDataSlice")]
pub(crate) struct PyDataSlice {
    step_index: usize,
    timestamp_ns: u64,
    active_universe: Vec<PySymbolHandle>,
    is_rebalance_day: bool,
    closes: Vec<f64>,
    bars: Vec<Option<PyBarRecord>>,
    bbos: Vec<PyBboQuote>,
    fundamentals: Vec<Option<PyFineFundamental>>,
}

impl PyDataSlice {
    fn from_core(data: &DataSlice, handles: &[PySymbolHandle]) -> Self {
        let n = handles.len();
        let mut closes = Vec::with_capacity(n);
        let mut bars = Vec::with_capacity(n);
        let mut bbos = Vec::with_capacity(n);
        let mut fundamentals = Vec::with_capacity(n);
        for h in handles {
            closes.push(data.close(h.handle));
            bars.push(data.bar(h.handle).map(PyBarRecord::from));
            bbos.push(PyBboQuote::from(data.bbo(h.handle)));
            fundamentals.push(data.fundamental(h.handle).map(PyFineFundamental::from));
        }
        let active_universe = data
            .active_universe()
            .iter()
            .filter_map(|sh| handles.get(sh.0).cloned())
            .collect();
        Self {
            step_index: data.step_index(),
            timestamp_ns: data.timestamp_ns(),
            active_universe,
            is_rebalance_day: data.is_universe_rebalance_day(),
            closes,
            bars,
            bbos,
            fundamentals,
        }
    }
}

#[pymethods]
impl PyDataSlice {
    #[getter]
    fn step_index(&self) -> usize {
        self.step_index
    }

    #[getter]
    fn timestamp_ns(&self) -> u64 {
        self.timestamp_ns
    }

    #[getter]
    fn active_universe(&self) -> Vec<PySymbolHandle> {
        self.active_universe.clone()
    }

    #[getter]
    fn is_universe_rebalance_day(&self) -> bool {
        self.is_rebalance_day
    }

    fn close(&self, symbol: &PySymbolHandle) -> f64 {
        self.closes.get(symbol.handle.0).copied().unwrap_or(0.0)
    }

    fn bar(&self, symbol: &PySymbolHandle) -> Option<PyBarRecord> {
        self.bars.get(symbol.handle.0).cloned().flatten()
    }

    fn bbo(&self, symbol: &PySymbolHandle) -> PyBboQuote {
        self.bbos
            .get(symbol.handle.0)
            .cloned()
            .unwrap_or(PyBboQuote {
                bid: 0.0,
                ask: 0.0,
                mid: 0.0,
                microprice: 0.0,
                bid_qty: 0,
                ask_qty: 0,
                imbalance: 0.0,
                spread_bps: 0.0,
            })
    }

    fn fundamental(&self, symbol: &PySymbolHandle) -> Option<PyFineFundamental> {
        self.fundamentals.get(symbol.handle.0).cloned().flatten()
    }
}

pub(crate) enum DeferredTradeAction {
    SetHoldings(SymbolHandle, f64, Execution),
    OrderLots(SymbolHandle, i64, Execution),
    QuoteTwoSided(SymbolHandle, f64, f64, i64, bool),
    Liquidate(SymbolHandle),
    LiquidateAll,
    Log(String),
}

#[pyclass(name = "NativeTradeContext")]
pub(crate) struct PyTradeContext {
    equity: f64,
    cash: f64,
    positions_lots: Vec<i64>,
    position_weights: Vec<f64>,
    round_trip_costs_bps: Vec<f64>,
    history_closes: Vec<Vec<f64>>,
    handles: Vec<PySymbolHandle>,
    pub(crate) actions: Vec<DeferredTradeAction>,
}

impl PyTradeContext {
    fn from_core(ctx: &TradeContext<'_>, handles: &[PySymbolHandle]) -> Self {
        let mut positions_lots = Vec::with_capacity(handles.len());
        let mut position_weights = Vec::with_capacity(handles.len());
        let mut round_trip_costs_bps = Vec::with_capacity(handles.len());
        for h in handles {
            positions_lots.push(ctx.position_lots(h.handle));
            position_weights.push(ctx.position_weight(h.handle));
            round_trip_costs_bps.push(ctx.estimated_round_trip_cost_bps(h.handle));
        }
        Self {
            equity: ctx.portfolio_equity(),
            cash: ctx.cash(),
            positions_lots,
            position_weights,
            round_trip_costs_bps,
            history_closes: ctx.history_closes().to_vec(),
            handles: handles.to_vec(),
            actions: Vec::new(),
        }
    }

    fn replay_into(self, ctx: &mut TradeContext<'_>) {
        for act in self.actions {
            match act {
                DeferredTradeAction::SetHoldings(s, w, ex) => ctx.set_holdings(s, w, ex),
                DeferredTradeAction::OrderLots(s, d, ex) => ctx.order_lots(s, d, ex),
                DeferredTradeAction::QuoteTwoSided(s, b, a, q, po) => {
                    ctx.quote_two_sided(s, b, a, q, po);
                }
                DeferredTradeAction::Liquidate(s) => ctx.liquidate(s),
                DeferredTradeAction::LiquidateAll => ctx.liquidate_all(),
                DeferredTradeAction::Log(m) => ctx.log(m),
            }
        }
    }
}

#[pymethods]
impl PyTradeContext {
    #[getter]
    fn portfolio_equity(&self) -> f64 {
        self.equity
    }

    #[getter]
    fn cash(&self) -> f64 {
        self.cash
    }

    fn position_lots(&self, symbol: &PySymbolHandle) -> i64 {
        self.positions_lots
            .get(symbol.handle.0)
            .copied()
            .unwrap_or(0)
    }

    fn position_weight(&self, symbol: &PySymbolHandle) -> f64 {
        self.position_weights
            .get(symbol.handle.0)
            .copied()
            .unwrap_or(0.0)
    }

    fn estimated_round_trip_cost_bps(&self, symbol: &PySymbolHandle) -> f64 {
        self.round_trip_costs_bps
            .get(symbol.handle.0)
            .copied()
            .unwrap_or(1.5)
    }

    #[pyo3(signature = (symbol, target_weight, execution=None))]
    fn set_holdings(
        &mut self,
        symbol: &PySymbolHandle,
        target_weight: f64,
        execution: Option<&Bound<'_, PyAny>>,
    ) {
        let ex = parse_execution(execution, Execution::AlmgrenChriss);
        self.actions.push(DeferredTradeAction::SetHoldings(
            symbol.handle,
            target_weight,
            ex,
        ));
    }

    #[pyo3(signature = (targets, execution=None))]
    fn set_portfolio_targets(
        &mut self,
        targets: &Bound<'_, PyAny>,
        execution: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        let ex = parse_execution(execution, Execution::AlmgrenChriss);
        if let Ok(dict) = targets.cast::<PyDict>() {
            for (k, v) in dict.iter() {
                let h = k.extract::<PyRef<'_, PySymbolHandle>>()?;
                let w = v.extract::<f64>()?;
                self.actions
                    .push(DeferredTradeAction::SetHoldings(h.handle, w, ex));
            }
            return Ok(());
        }
        let seq = targets.cast::<PyList>().map_err(|_| {
            PyValueError::new_err("targets must be a dict or list of (SymbolHandle, weight)")
        });
        if let Ok(list) = seq {
            for item in list.iter() {
                let tup = item.cast::<PyTuple>()?;
                let h = tup.get_item(0)?.extract::<PyRef<'_, PySymbolHandle>>()?;
                let w = tup.get_item(1)?.extract::<f64>()?;
                self.actions
                    .push(DeferredTradeAction::SetHoldings(h.handle, w, ex));
            }
            return Ok(());
        }
        for item in targets.try_iter()? {
            let obj = item?;
            let tup = obj.cast::<PyTuple>()?;
            let h = tup.get_item(0)?.extract::<PyRef<'_, PySymbolHandle>>()?;
            let w = tup.get_item(1)?.extract::<f64>()?;
            self.actions
                .push(DeferredTradeAction::SetHoldings(h.handle, w, ex));
        }
        Ok(())
    }

    #[pyo3(signature = (symbol, delta_lots, execution=None))]
    fn order_lots(
        &mut self,
        symbol: &PySymbolHandle,
        delta_lots: i64,
        execution: Option<&Bound<'_, PyAny>>,
    ) {
        let ex = parse_execution(execution, Execution::Market);
        self.actions.push(DeferredTradeAction::OrderLots(
            symbol.handle,
            delta_lots,
            ex,
        ));
    }

    #[pyo3(signature = (symbol, bid_price, ask_price, quote_lots, post_only=true))]
    fn quote_two_sided(
        &mut self,
        symbol: &PySymbolHandle,
        bid_price: f64,
        ask_price: f64,
        quote_lots: i64,
        post_only: bool,
    ) {
        self.actions.push(DeferredTradeAction::QuoteTwoSided(
            symbol.handle,
            bid_price,
            ask_price,
            quote_lots,
            post_only,
        ));
    }

    fn liquidate(&mut self, symbol: &PySymbolHandle) {
        self.actions
            .push(DeferredTradeAction::Liquidate(symbol.handle));
    }

    fn liquidate_all(&mut self) {
        self.actions.push(DeferredTradeAction::LiquidateAll);
    }

    #[pyo3(signature = (symbols, optimizer=None, covariance=None, lookback_bars=63))]
    fn optimize_portfolio(
        &self,
        symbols: &Bound<'_, PyAny>,
        optimizer: Option<&Bound<'_, PyAny>>,
        covariance: Option<&Bound<'_, PyAny>>,
        lookback_bars: usize,
    ) -> PyResult<Vec<(PySymbolHandle, f64)>> {
        let mut shs = Vec::new();
        for item in symbols.try_iter()? {
            let obj = item?;
            let h = obj.extract::<PyRef<'_, PySymbolHandle>>()?;
            shs.push(h.handle);
        }
        let opt = parse_optimizer(optimizer);
        let cov = parse_covariance(covariance);
        let raw =
            compute_script_portfolio_weights(&self.history_closes, &shs, opt, cov, lookback_bars);
        Ok(raw
            .into_iter()
            .filter_map(|(sh, w)| self.handles.get(sh.0).cloned().map(|ph| (ph, w)))
            .collect())
    }

    fn log(&mut self, message: &str) {
        self.actions
            .push(DeferredTradeAction::Log(message.to_owned()));
    }
}

#[pyclass(name = "NativeScriptBacktestRun")]
pub(crate) struct PyScriptBacktestRun {
    results_json_str: String,
    report: PyReport,
    final_equity: f64,
    total_return_pct: f64,
    sharpe_ratio: f64,
    max_drawdown_pct: f64,
}

#[pymethods]
impl PyScriptBacktestRun {
    #[getter]
    fn final_equity(&self) -> f64 {
        self.final_equity
    }

    #[getter]
    fn total_return_pct(&self) -> f64 {
        self.total_return_pct
    }

    #[getter]
    fn sharpe_ratio(&self) -> f64 {
        self.sharpe_ratio
    }

    #[getter]
    fn max_drawdown_pct(&self) -> f64 {
        self.max_drawdown_pct
    }

    fn results_json(&self) -> &str {
        &self.results_json_str
    }

    fn report(&self) -> PyReport {
        self.report.clone()
    }

    fn to_text(&self) -> &str {
        self.report.to_text()
    }

    fn to_html(&self) -> &str {
        self.report.to_html()
    }
}

struct PyScriptBridge<'py> {
    py: Python<'py>,
    strategy: Bound<'py, PyAny>,
    name: String,
    handles: Vec<PySymbolHandle>,
    callback_err: Option<PyErr>,
}

impl StrategyScript for PyScriptBridge<'_> {
    fn strategy_name(&self) -> Option<&str> {
        Some(&self.name)
    }

    fn initialize(&mut self, ctx: &mut SetupContext) {
        if self.callback_err.is_some() {
            return;
        }
        let owned = std::mem::take(ctx);
        let py_setup = match Py::new(
            self.py,
            PySetupContext {
                inner: owned,
                handles: Vec::new(),
            },
        ) {
            Ok(s) => s,
            Err(e) => {
                self.callback_err = Some(e);
                return;
            }
        };
        if let Err(e) = self
            .strategy
            .call_method1("initialize", (py_setup.bind(self.py),))
        {
            self.callback_err = Some(e);
            return;
        }
        let mut borrowed = py_setup.borrow_mut(self.py);
        *ctx = std::mem::take(&mut borrowed.inner);
        self.handles = std::mem::take(&mut borrowed.handles);
    }

    fn on_data(&mut self, ctx: &mut TradeContext<'_>, data: &DataSlice) {
        if self.callback_err.is_some() {
            return;
        }
        let py_tctx = match Py::new(self.py, PyTradeContext::from_core(ctx, &self.handles)) {
            Ok(t) => t,
            Err(e) => {
                self.callback_err = Some(e);
                return;
            }
        };
        let py_data = match Py::new(self.py, PyDataSlice::from_core(data, &self.handles)) {
            Ok(d) => d,
            Err(e) => {
                self.callback_err = Some(e);
                return;
            }
        };
        if let Err(e) = self
            .strategy
            .call_method1("on_data", (py_tctx.bind(self.py), py_data.bind(self.py)))
        {
            self.callback_err = Some(e);
            return;
        }
        let mut borrowed = py_tctx.borrow_mut(self.py);
        let actions = std::mem::take(&mut borrowed.actions);
        let dummy = PyTradeContext {
            equity: 0.0,
            cash: 0.0,
            positions_lots: Vec::new(),
            position_weights: Vec::new(),
            round_trip_costs_bps: Vec::new(),
            history_closes: Vec::new(),
            handles: Vec::new(),
            actions,
        };
        dummy.replay_into(ctx);
    }

    fn on_end_of_algorithm(&mut self, ctx: &mut TradeContext<'_>) {
        if self.callback_err.is_some()
            || !self
                .strategy
                .hasattr("on_end_of_algorithm")
                .unwrap_or(false)
        {
            return;
        }
        let py_tctx = match Py::new(self.py, PyTradeContext::from_core(ctx, &self.handles)) {
            Ok(t) => t,
            Err(e) => {
                self.callback_err = Some(e);
                return;
            }
        };
        if let Err(e) = self
            .strategy
            .call_method1("on_end_of_algorithm", (py_tctx.bind(self.py),))
        {
            self.callback_err = Some(e);
            return;
        }
        let mut borrowed = py_tctx.borrow_mut(self.py);
        let actions = std::mem::take(&mut borrowed.actions);
        let dummy = PyTradeContext {
            equity: 0.0,
            cash: 0.0,
            positions_lots: Vec::new(),
            position_weights: Vec::new(),
            round_trip_costs_bps: Vec::new(),
            history_closes: Vec::new(),
            handles: Vec::new(),
            actions,
        };
        dummy.replay_into(ctx);
    }
}

#[pyfunction]
#[pyo3(signature = (strategy, name=None))]
pub(crate) fn run_strategy_script(
    py: Python<'_>,
    strategy: Bound<'_, PyAny>,
    name: Option<&str>,
) -> PyResult<PyScriptBacktestRun> {
    let cls_name = match name {
        Some(n) if !n.trim().is_empty() => n.trim().to_owned(),
        _ => strategy
            .get_type()
            .name()
            .map(|n| n.to_string())
            .unwrap_or_else(|_| String::from("CustomStrategy")),
    };
    let mut bridge = PyScriptBridge {
        py,
        strategy,
        name: cls_name,
        handles: Vec::new(),
        callback_err: None,
    };
    let run = Runner::backtest(&mut bridge);
    if let Some(err) = bridge.callback_err {
        return Err(err);
    }
    let run = run.map_err(to_py_err)?;
    let results_json_str = to_json_err(&run.results).map_err(|_| {
        to_py_err(StrxError::invalid(
            "script.results_json",
            "failed serializing ScriptBacktestResults",
        ))
    })?;
    let report = PyReport::from_core(&run.report)?;
    Ok(PyScriptBacktestRun {
        results_json_str,
        report,
        final_equity: run.results.final_equity,
        total_return_pct: run.results.total_return_pct,
        sharpe_ratio: run.results.sharpe_ratio,
        max_drawdown_pct: run.results.max_drawdown_pct,
    })
}

impl StrategyScript for &mut PyScriptBridge<'_> {
    fn strategy_name(&self) -> Option<&str> {
        (**self).strategy_name()
    }
    fn initialize(&mut self, ctx: &mut SetupContext) {
        (**self).initialize(ctx);
    }
    fn on_data(&mut self, ctx: &mut TradeContext<'_>, data: &DataSlice) {
        (**self).on_data(ctx, data);
    }
    fn on_end_of_algorithm(&mut self, ctx: &mut TradeContext<'_>) {
        (**self).on_end_of_algorithm(ctx);
    }
}

pub(crate) fn register_script_classes(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<PySymbolHandle>()?;
    m.add_class::<PyCoarseAsset>()?;
    m.add_class::<PyFineFundamental>()?;
    m.add_class::<PyBboQuote>()?;
    m.add_class::<PyBarRecord>()?;
    m.add_class::<PyScalarIndicator>()?;
    m.add_class::<PyBollingerIndicator>()?;
    m.add_class::<PyKalmanSpreadIndicator>()?;
    m.add_class::<PySviSurfaceIndicator>()?;
    m.add_class::<PyMlModelIndicator>()?;
    m.add_class::<PySetupContext>()?;
    m.add_class::<PyDataSlice>()?;
    m.add_class::<PyTradeContext>()?;
    m.add_class::<PyScriptBacktestRun>()?;
    m.add_function(wrap_pyfunction!(run_strategy_script, m)?)?;
    Ok(())
}
