//! `wasm-bindgen` bridge executing JavaScript/TypeScript `Strategy` (`initialize` + `onData`)
//! scripts directly inside Rust's [`stratyx::script::Runner::backtest`] for 100% cross-language
//! numerical & tearsheet parity.

use std::cell::RefCell;
use std::rc::Rc;

use js_sys::{Array, Float64Array, Function as JsFunction, Object, Reflect};
use stratyx::{
    Show,
    script::{
        AccountType, Atr, Bollinger, CoarseAsset, Covariance, DataSlice, Ema, Execution,
        ExecutionModel, FineFundamental, KalmanSpread, MlModelHandle, MlModelSpec, Ofi, Optimizer,
        QueueModel, Resolution, RiskLimits, RollingVol, Rsi, Runner, ScriptBacktestRun,
        SetupContext, Sma, StrategyScript, SviSurface, SymbolHandle, TradeContext, Vpin,
        compute_script_portfolio_weights,
    },
};
use wasm_bindgen::prelude::*;

use crate::{
    WasmReport, get_bool_prop, get_f64_prop, get_str_prop, serialize_wasm_json, set_prop,
    to_wasm_err,
};

/// Completed unified `Strategy` script backtest output in WebAssembly.
#[wasm_bindgen(js_name = ScriptBacktestRun)]
pub struct WasmScriptBacktestRun {
    inner: ScriptBacktestRun,
}

#[wasm_bindgen(js_class = ScriptBacktestRun)]
impl WasmScriptBacktestRun {
    /// Ending net portfolio equity.
    #[wasm_bindgen(js_name = finalEquity)]
    #[must_use]
    pub fn final_equity(&self) -> f64 {
        self.inner.results.final_equity
    }

    /// Cumulative percentage return.
    #[wasm_bindgen(js_name = totalReturnPct)]
    #[must_use]
    pub fn total_return_pct(&self) -> f64 {
        self.inner.results.total_return_pct
    }

    /// Annualized Sharpe ratio.
    #[wasm_bindgen(js_name = sharpeRatio)]
    #[must_use]
    pub fn sharpe_ratio(&self) -> f64 {
        self.inner.results.sharpe_ratio
    }

    /// Peak-to-trough percentage drawdown.
    #[wasm_bindgen(js_name = maxDrawdownPct)]
    #[must_use]
    pub fn max_drawdown_pct(&self) -> f64 {
        self.inner.results.max_drawdown_pct
    }

    /// Net equity curve as a typed `Float64Array`.
    #[wasm_bindgen(js_name = equityCurveArray)]
    #[must_use]
    pub fn equity_curve_array(&self) -> Float64Array {
        Float64Array::from(self.inner.results.equity_curve.as_slice())
    }

    /// Full `ScriptBacktestResults` serialized as JSON.
    ///
    /// # Errors
    ///
    /// Throws if JSON serialization fails.
    #[wasm_bindgen(js_name = resultsJson)]
    pub fn results_json(&self) -> Result<String, JsValue> {
        serialize_wasm_json(&self.inner.results)
    }

    /// Structured [`WasmReport`] tearsheet.
    ///
    /// # Errors
    ///
    /// Throws if report JSON serialization fails.
    pub fn report(&self) -> Result<WasmReport, JsValue> {
        WasmReport::from_core(&self.inner.report)
    }

    /// 80-column ASCII desk blotter.
    #[must_use]
    pub fn text(&self) -> String {
        self.inner.to_text()
    }

    /// 80-column ASCII desk blotter (`toText()` alias).
    #[wasm_bindgen(js_name = toText)]
    #[must_use]
    pub fn to_text(&self) -> String {
        self.inner.to_text()
    }

    /// Self-contained HTML5 + inline-SVG tearsheet.
    #[wasm_bindgen(js_name = toHtml)]
    #[must_use]
    pub fn to_html(&self) -> String {
        self.inner.to_html()
    }
}

enum WasmIndSlot {
    Ema(Ema),
    Sma(Sma),
    Rsi(Rsi),
    Atr(Atr),
    RollingVol(RollingVol),
    Ofi(Ofi),
    Vpin(Vpin),
    Bollinger(Bollinger),
    Kalman(KalmanSpread),
    Svi(SviSurface),
    Ml(MlModelHandle),
}

fn parse_js_resolution(val: &JsValue, default: Resolution) -> Resolution {
    if let Some(s) = val.as_string() {
        return match s.as_str() {
            "TickL3" => Resolution::TickL3,
            "Second" => Resolution::Second,
            "Minute" => Resolution::Minute,
            "Hour" => Resolution::Hour,
            "Daily" => Resolution::Daily,
            "Monthly" => Resolution::Monthly,
            _ => default,
        };
    }
    if val.is_object() {
        let tag = get_str_prop(val, "kind").unwrap_or_default();
        let n = get_f64_prop(val, "param").unwrap_or(1.0).max(1.0);
        return match tag.as_str() {
            "TickL3" => Resolution::TickL3,
            "Second" => Resolution::Second,
            "Minute" => Resolution::Minute,
            "Hour" => Resolution::Hour,
            "Daily" => Resolution::Daily,
            "Monthly" => Resolution::Monthly,
            "Tick" => Resolution::Tick(n as u32),
            "Volume" => Resolution::Volume(n as i64),
            "Dollar" => Resolution::Dollar(n as u64),
            "DollarImbalance" => Resolution::DollarImbalance(n as u64),
            "VolumeImbalance" => Resolution::VolumeImbalance(n as i64),
            _ => default,
        };
    }
    default
}

fn parse_js_execution(s: Option<&str>, default: Execution) -> Execution {
    match s.unwrap_or("") {
        "Market" => Execution::Market,
        "PostOnlyPeg" => Execution::PostOnlyPeg,
        "Twap" => Execution::Twap,
        "Vwap" => Execution::Vwap,
        "AlmgrenChriss" => Execution::AlmgrenChriss,
        "ObizhaevaWang" => Execution::ObizhaevaWang,
        _ => default,
    }
}

fn parse_js_optimizer(s: Option<&str>) -> Optimizer {
    match s.unwrap_or("") {
        "EqualWeight" => Optimizer::EqualWeight,
        "InverseVol" => Optimizer::InverseVol,
        "RiskParity" => Optimizer::RiskParity,
        "MinVariance" => Optimizer::MinVariance,
        "MaxSharpe" => Optimizer::MaxSharpe,
        _ => Optimizer::Hrp,
    }
}

fn parse_js_covariance(s: Option<&str>) -> Covariance {
    match s.unwrap_or("") {
        "Sample" => Covariance::Sample,
        "Ewma" => Covariance::Ewma,
        "LedoitWolf" => Covariance::LedoitWolf,
        _ => Covariance::Denoised,
    }
}

struct WasmScriptBridge<'a> {
    name: String,
    on_init: &'a JsFunction,
    on_data: &'a JsFunction,
    on_end: Option<JsFunction>,
    symbols: Vec<String>,
    indicators: Vec<WasmIndSlot>,
    callback_err: Rc<RefCell<Option<JsValue>>>,
}

impl WasmScriptBridge<'_> {
    fn snapshot_indicators(&self) -> Array {
        let arr = Array::new();
        for slot in &self.indicators {
            let obj = Object::new();
            match slot {
                WasmIndSlot::Ema(x) => {
                    set_prop(&obj, "ready", &JsValue::from_bool(x.is_ready()));
                    set_prop(&obj, "value", &JsValue::from_f64(x.value()));
                }
                WasmIndSlot::Sma(x) => {
                    set_prop(&obj, "ready", &JsValue::from_bool(x.is_ready()));
                    set_prop(&obj, "value", &JsValue::from_f64(x.value()));
                }
                WasmIndSlot::Rsi(x) => {
                    set_prop(&obj, "ready", &JsValue::from_bool(x.is_ready()));
                    set_prop(&obj, "value", &JsValue::from_f64(x.value()));
                }
                WasmIndSlot::Atr(x) => {
                    set_prop(&obj, "ready", &JsValue::from_bool(x.is_ready()));
                    set_prop(&obj, "value", &JsValue::from_f64(x.value()));
                }
                WasmIndSlot::RollingVol(x) => {
                    set_prop(&obj, "ready", &JsValue::from_bool(x.is_ready()));
                    set_prop(&obj, "value", &JsValue::from_f64(x.value()));
                }
                WasmIndSlot::Ofi(x) => {
                    set_prop(&obj, "ready", &JsValue::from_bool(x.is_ready()));
                    set_prop(&obj, "value", &JsValue::from_f64(x.value()));
                }
                WasmIndSlot::Vpin(x) => {
                    set_prop(&obj, "ready", &JsValue::from_bool(x.is_ready()));
                    set_prop(&obj, "value", &JsValue::from_f64(x.value()));
                }
                WasmIndSlot::Bollinger(x) => {
                    set_prop(&obj, "ready", &JsValue::from_bool(x.is_ready()));
                    set_prop(&obj, "upper", &JsValue::from_f64(x.upper()));
                    set_prop(&obj, "middle", &JsValue::from_f64(x.middle()));
                    set_prop(&obj, "lower", &JsValue::from_f64(x.lower()));
                    set_prop(&obj, "percentB", &JsValue::from_f64(x.percent_b()));
                }
                WasmIndSlot::Kalman(x) => {
                    set_prop(&obj, "ready", &JsValue::from_bool(x.is_ready()));
                    set_prop(&obj, "hedgeRatio", &JsValue::from_f64(x.hedge_ratio()));
                    set_prop(&obj, "spread", &JsValue::from_f64(x.spread()));
                    set_prop(&obj, "zScore", &JsValue::from_f64(x.z_score()));
                }
                WasmIndSlot::Svi(x) => {
                    set_prop(&obj, "ready", &JsValue::from_bool(x.is_ready()));
                    set_prop(&obj, "atmVol", &JsValue::from_f64(x.atm_vol()));
                    set_prop(&obj, "skewRho", &JsValue::from_f64(x.skew_rho()));
                    set_prop(
                        &obj,
                        "mispricingBps",
                        &JsValue::from_f64(x.mispricing_bps()),
                    );
                    set_prop(
                        &obj,
                        "netDeltaPerLot",
                        &JsValue::from_f64(x.net_delta_per_lot()),
                    );
                }
                WasmIndSlot::Ml(x) => {
                    set_prop(&obj, "ready", &JsValue::from_bool(x.is_ready()));
                    set_prop(
                        &obj,
                        "predBps",
                        &JsValue::from_f64(x.current_prediction_bps()),
                    );
                    set_prop(&obj, "confidence", &JsValue::from_f64(x.confidence()));
                }
            }
            arr.push(&obj);
        }
        arr
    }

    fn apply_js_commands(cmds_val: &JsValue, ctx: &mut TradeContext<'_>) {
        if !Array::is_array(cmds_val) {
            return;
        }
        for item in Array::from(cmds_val).iter() {
            let Some(kind) = get_str_prop(&item, "kind") else {
                continue;
            };
            match kind.as_str() {
                "setHoldings" => {
                    let sym = SymbolHandle(get_f64_prop(&item, "idx").unwrap_or(0.0) as usize);
                    let w = get_f64_prop(&item, "weight").unwrap_or(0.0);
                    let ex = parse_js_execution(
                        get_str_prop(&item, "exec").as_deref(),
                        Execution::AlmgrenChriss,
                    );
                    ctx.set_holdings(sym, w, ex);
                }
                "optimizeAndSet" => {
                    if let Ok(idxs_val) = Reflect::get(&item, &JsValue::from_str("indices"))
                        && Array::is_array(&idxs_val)
                    {
                        let shs: Vec<SymbolHandle> = Array::from(&idxs_val)
                            .iter()
                            .filter_map(|v| v.as_f64().map(|n| SymbolHandle(n as usize)))
                            .collect();
                        let opt = parse_js_optimizer(get_str_prop(&item, "optimizer").as_deref());
                        let cov = parse_js_covariance(get_str_prop(&item, "covariance").as_deref());
                        let lb = get_f64_prop(&item, "lookback").unwrap_or(63.0) as usize;
                        let ex = parse_js_execution(
                            get_str_prop(&item, "exec").as_deref(),
                            Execution::AlmgrenChriss,
                        );
                        let weights = compute_script_portfolio_weights(
                            ctx.history_closes(),
                            &shs,
                            opt,
                            cov,
                            lb,
                        );
                        ctx.set_portfolio_targets(&weights, ex);
                    }
                }
                "orderLots" => {
                    let sym = SymbolHandle(get_f64_prop(&item, "idx").unwrap_or(0.0) as usize);
                    let d = get_f64_prop(&item, "delta").unwrap_or(0.0) as i64;
                    let ex = parse_js_execution(
                        get_str_prop(&item, "exec").as_deref(),
                        Execution::Market,
                    );
                    ctx.order_lots(sym, d, ex);
                }
                "quoteTwoSided" => {
                    let sym = SymbolHandle(get_f64_prop(&item, "idx").unwrap_or(0.0) as usize);
                    let bid = get_f64_prop(&item, "bid").unwrap_or(0.0);
                    let ask = get_f64_prop(&item, "ask").unwrap_or(0.0);
                    let lots = get_f64_prop(&item, "lots").unwrap_or(0.0) as i64;
                    let po = get_bool_prop(&item, "postOnly");
                    ctx.quote_two_sided(sym, bid, ask, lots, po);
                }
                "liquidate" => {
                    let sym = SymbolHandle(get_f64_prop(&item, "idx").unwrap_or(0.0) as usize);
                    ctx.liquidate(sym);
                }
                "liquidateAll" => ctx.liquidate_all(),
                "log" => {
                    if let Some(m) = get_str_prop(&item, "msg") {
                        ctx.log(m);
                    }
                }
                _ => {}
            }
        }
    }
}

impl StrategyScript for &mut WasmScriptBridge<'_> {
    fn strategy_name(&self) -> Option<&str> {
        Some(&self.name)
    }

    fn initialize(&mut self, ctx: &mut SetupContext) {
        if self.callback_err.borrow().is_some() {
            return;
        }
        let spec_val = match self.on_init.call0(&JsValue::NULL) {
            Ok(v) => v,
            Err(e) => {
                *self.callback_err.borrow_mut() = Some(e);
                return;
            }
        };
        if let Ok(st) = Reflect::get(&spec_val, &JsValue::from_str("start"))
            && Array::is_array(&st)
        {
            let a = Array::from(&st);
            if a.length() >= 3 {
                let y = a.get(0).as_f64().unwrap_or(2024.0) as i32;
                let m = a.get(1).as_f64().unwrap_or(1.0) as u32;
                let d = a.get(2).as_f64().unwrap_or(1.0) as u32;
                let hh = a.get(3).as_f64().unwrap_or(0.0) as u32;
                let mm = a.get(4).as_f64().unwrap_or(0.0) as u32;
                let ss = a.get(5).as_f64().unwrap_or(0.0) as u32;
                ctx.set_start_datetime(y, m, d, hh, mm, ss);
            }
        }
        if let Ok(en) = Reflect::get(&spec_val, &JsValue::from_str("end"))
            && Array::is_array(&en)
        {
            let a = Array::from(&en);
            if a.length() >= 3 {
                let y = a.get(0).as_f64().unwrap_or(2025.0) as i32;
                let m = a.get(1).as_f64().unwrap_or(12.0) as u32;
                let d = a.get(2).as_f64().unwrap_or(31.0) as u32;
                let hh = a.get(3).as_f64().unwrap_or(23.0) as u32;
                let mm = a.get(4).as_f64().unwrap_or(59.0) as u32;
                let ss = a.get(5).as_f64().unwrap_or(59.0) as u32;
                ctx.set_end_datetime(y, m, d, hh, mm, ss);
            }
        }
        if let Some(cash) = get_f64_prop(&spec_val, "cash") {
            ctx.set_cash(cash);
        }
        if let Ok(em) = Reflect::get(&spec_val, &JsValue::from_str("executionModel"))
            && em.is_object()
        {
            let acc_kind = get_str_prop(&em, "accountKind").unwrap_or_default();
            let account = match acc_kind.as_str() {
                "Cash" => AccountType::Cash,
                "CrossMargin" => AccountType::CrossMargin {
                    max_leverage: get_f64_prop(&em, "maxLeverage").unwrap_or(5.0).max(1.0),
                },
                _ => AccountType::PortfolioMargin,
            };
            let qm = match get_str_prop(&em, "queueModel").as_deref() {
                Some("ExactL3Fifo") => QueueModel::ExactL3Fifo,
                Some("ProRata") => QueueModel::ProRata,
                Some("PessimisticTail") => QueueModel::PessimisticTail,
                _ => QueueModel::PowerLawFifo,
            };
            ctx.set_execution_model(ExecutionModel {
                account,
                maker_bps: get_f64_prop(&em, "makerBps").unwrap_or(-0.2),
                taker_bps: get_f64_prop(&em, "takerBps").unwrap_or(1.0),
                latency_us: get_f64_prop(&em, "latencyUs").unwrap_or(50.0) as u64,
                queue_model: qm,
            });
        }
        if let Ok(rl) = Reflect::get(&spec_val, &JsValue::from_str("riskLimits"))
            && rl.is_object()
        {
            ctx.set_risk_limits(RiskLimits {
                max_position_pct: get_f64_prop(&rl, "maxPositionPct").unwrap_or(1.0),
                max_order_lots: get_f64_prop(&rl, "maxOrderLots").unwrap_or(5_000.0) as i64,
                max_position_lots: get_f64_prop(&rl, "maxPositionLots").unwrap_or(25_000.0) as i64,
                max_drawdown_pct: get_f64_prop(&rl, "maxDrawdownPct").unwrap_or(15.0),
                price_collar_bps: get_f64_prop(&rl, "priceCollarBps").unwrap_or(300.0),
            });
        }

        if let Ok(subs_val) = Reflect::get(&spec_val, &JsValue::from_str("subs"))
            && Array::is_array(&subs_val)
        {
            for item in Array::from(&subs_val).iter() {
                let sym = get_str_prop(&item, "symbol").unwrap_or_else(|| String::from("AAPL"));
                let kind = get_str_prop(&item, "kind").unwrap_or_else(|| String::from("Equity"));
                let venue = get_str_prop(&item, "venue").unwrap_or_default();
                let res_val =
                    Reflect::get(&item, &JsValue::from_str("resolution")).unwrap_or(JsValue::NULL);
                match kind.as_str() {
                    "Crypto" => {
                        let _ = ctx.add_crypto(
                            &sym,
                            parse_js_resolution(&res_val, Resolution::Hour),
                            &venue,
                        );
                    }
                    "Future" => {
                        let _ = ctx.add_future(
                            &sym,
                            parse_js_resolution(&res_val, Resolution::Hour),
                            &venue,
                        );
                    }
                    "Forex" => {
                        let _ = ctx.add_forex(
                            &sym,
                            parse_js_resolution(&res_val, Resolution::Hour),
                            &venue,
                        );
                    }
                    "Option" => {
                        let _ = ctx.add_option(
                            &sym,
                            parse_js_resolution(&res_val, Resolution::Hour),
                            &venue,
                        );
                    }
                    "Rates" => {
                        let _ = ctx.add_rates(
                            &sym,
                            parse_js_resolution(&res_val, Resolution::Daily),
                            &venue,
                        );
                    }
                    "Credit" => {
                        let _ = ctx.add_credit(
                            &sym,
                            parse_js_resolution(&res_val, Resolution::Daily),
                            &venue,
                        );
                    }
                    _ => {
                        let _ = ctx.add_equity(
                            &sym,
                            parse_js_resolution(&res_val, Resolution::Daily),
                            &venue,
                        );
                    }
                }
            }
        }

        if let Ok(uni_val) = Reflect::get(&spec_val, &JsValue::from_str("universe"))
            && uni_val.is_object()
        {
            let src =
                get_str_prop(&uni_val, "source").unwrap_or_else(|| String::from("us_equities"));
            let reb_val =
                Reflect::get(&uni_val, &JsValue::from_str("rebalance")).unwrap_or(JsValue::NULL);
            let reb = parse_js_resolution(&reb_val, Resolution::Monthly);
            let coarse_fn = Reflect::get(&uni_val, &JsValue::from_str("coarse"))
                .ok()
                .and_then(|v| v.dyn_into::<JsFunction>().ok());
            let fine_fn = Reflect::get(&uni_val, &JsValue::from_str("fine"))
                .ok()
                .and_then(|v| v.dyn_into::<JsFunction>().ok());
            let err_c = Rc::clone(&self.callback_err);
            let err_f = Rc::clone(&self.callback_err);
            if let (Some(cfn), Some(ffn)) = (coarse_fn, fine_fn) {
                ctx.add_universe(
                    &src,
                    reb,
                    move |assets: &[CoarseAsset]| -> Vec<String> {
                        let arr = Array::new();
                        for a in assets {
                            let o = Object::new();
                            set_prop(&o, "symbol", &JsValue::from_str(&a.symbol));
                            set_prop(&o, "price", &JsValue::from_f64(a.price));
                            set_prop(&o, "dollarVolume", &JsValue::from_f64(a.dollar_volume));
                            set_prop(
                                &o,
                                "hasFundamentals",
                                &JsValue::from_bool(a.has_fundamentals),
                            );
                            arr.push(&o);
                        }
                        match cfn.call1(&JsValue::NULL, &arr) {
                            Ok(res) if Array::is_array(&res) => Array::from(&res)
                                .iter()
                                .filter_map(|v| v.as_string())
                                .collect(),
                            Ok(_) => Vec::new(),
                            Err(e) => {
                                *err_c.borrow_mut() = Some(e);
                                Vec::new()
                            }
                        }
                    },
                    move |funds: &[FineFundamental]| -> Vec<String> {
                        let arr = Array::new();
                        for f in funds {
                            let o = Object::new();
                            set_prop(&o, "symbol", &JsValue::from_str(&f.symbol));
                            set_prop(&o, "eps", &JsValue::from_f64(f.eps));
                            set_prop(&o, "peRatio", &JsValue::from_f64(f.pe_ratio));
                            set_prop(&o, "roe", &JsValue::from_f64(f.roe));
                            set_prop(&o, "epsGrowthYoy", &JsValue::from_f64(f.eps_growth_yoy));
                            set_prop(&o, "marketCapUsd", &JsValue::from_f64(f.market_cap_usd));
                            set_prop(&o, "dividendYield", &JsValue::from_f64(f.dividend_yield));
                            arr.push(&o);
                        }
                        match ffn.call1(&JsValue::NULL, &arr) {
                            Ok(res) if Array::is_array(&res) => Array::from(&res)
                                .iter()
                                .filter_map(|v| v.as_string())
                                .collect(),
                            Ok(_) => Vec::new(),
                            Err(e) => {
                                *err_f.borrow_mut() = Some(e);
                                Vec::new()
                            }
                        }
                    },
                );
            }
        }

        self.symbols = ctx
            .subscriptions()
            .iter()
            .map(|s| s.symbol.clone())
            .collect();

        if let Ok(inds_val) = Reflect::get(&spec_val, &JsValue::from_str("indicators"))
            && Array::is_array(&inds_val)
        {
            for item in Array::from(&inds_val).iter() {
                let kind = get_str_prop(&item, "kind").unwrap_or_default();
                let sym = SymbolHandle(get_f64_prop(&item, "sym").unwrap_or(0.0) as usize);
                let period = get_f64_prop(&item, "period").unwrap_or(14.0) as usize;
                let slot = match kind.as_str() {
                    "ema" => WasmIndSlot::Ema(ctx.ema(sym, period)),
                    "sma" => WasmIndSlot::Sma(ctx.sma(sym, period)),
                    "rsi" => WasmIndSlot::Rsi(ctx.rsi(sym, period)),
                    "atr" => WasmIndSlot::Atr(ctx.atr(sym, period)),
                    "rollingVol" => WasmIndSlot::RollingVol(ctx.rolling_vol(sym, period)),
                    "ofi" => WasmIndSlot::Ofi(ctx.ofi(sym, period)),
                    "vpin" => WasmIndSlot::Vpin(ctx.vpin(sym, period)),
                    "bollinger" => {
                        let sd = get_f64_prop(&item, "numStd").unwrap_or(2.0);
                        WasmIndSlot::Bollinger(ctx.bollinger(sym, period, sd))
                    }
                    "kalman" => {
                        let sym_b =
                            SymbolHandle(get_f64_prop(&item, "symB").unwrap_or(1.0) as usize);
                        WasmIndSlot::Kalman(ctx.kalman_spread(sym, sym_b))
                    }
                    "svi" => WasmIndSlot::Svi(ctx.svi_surface(sym)),
                    "ml" => {
                        let feats: Vec<String> =
                            Reflect::get(&item, &JsValue::from_str("features"))
                                .ok()
                                .filter(Array::is_array)
                                .map(|v| {
                                    Array::from(&v)
                                        .iter()
                                        .filter_map(|x| x.as_string())
                                        .collect()
                                })
                                .unwrap_or_else(|| vec![String::from("ofi_zscore")]);
                        let refs: Vec<&str> = feats.iter().map(String::as_str).collect();
                        let h_bars =
                            get_f64_prop(&item, "targetHorizonBars").unwrap_or(5.0) as usize;
                        let tr_bars =
                            get_f64_prop(&item, "trainWindowBars").unwrap_or(120.0) as usize;
                        let ret_bars =
                            get_f64_prop(&item, "retrainEveryBars").unwrap_or(25.0) as usize;
                        let p_bars =
                            get_f64_prop(&item, "purgeEmbargoBars").unwrap_or(5.0) as usize;
                        let ml_spec = MlModelSpec::walk_forward_ridge_gbdt(&refs)
                            .target_horizon_bars(h_bars)
                            .train_window_bars(tr_bars)
                            .retrain_every_bars(ret_bars)
                            .purge_embargo_bars(p_bars);
                        WasmIndSlot::Ml(ctx.add_ml_model(sym, ml_spec))
                    }
                    _ => WasmIndSlot::Ema(ctx.ema(sym, period)),
                };
                self.indicators.push(slot);
            }
        }
    }

    fn on_data(&mut self, ctx: &mut TradeContext<'_>, data: &DataSlice) {
        if self.callback_err.borrow().is_some() {
            return;
        }
        let n = self.symbols.len();
        let state = Object::new();
        set_prop(
            &state,
            "stepIndex",
            &JsValue::from_f64(data.step_index() as f64),
        );
        set_prop(
            &state,
            "timestampNs",
            &JsValue::from_f64(data.timestamp_ns() as f64),
        );
        set_prop(
            &state,
            "isUniverseRebalanceDay",
            &JsValue::from_bool(data.is_universe_rebalance_day()),
        );
        set_prop(
            &state,
            "portfolioEquity",
            &JsValue::from_f64(ctx.portfolio_equity()),
        );
        set_prop(&state, "cash", &JsValue::from_f64(ctx.cash()));

        let active_arr = Array::new();
        for sh in data.active_universe() {
            active_arr.push(&JsValue::from_f64(sh.0 as f64));
        }
        set_prop(&state, "activeIndices", &active_arr);

        let bars_arr = Array::new();
        let bbos_arr = Array::new();
        let funds_arr = Array::new();
        let lots_arr = Array::new();
        let weights_arr = Array::new();
        let costs_arr = Array::new();
        let closes_arr = Array::new();

        for idx in 0..n {
            let sh = SymbolHandle(idx);
            closes_arr.push(&JsValue::from_f64(data.close(sh)));
            lots_arr.push(&JsValue::from_f64(ctx.position_lots(sh) as f64));
            weights_arr.push(&JsValue::from_f64(ctx.position_weight(sh)));
            costs_arr.push(&JsValue::from_f64(ctx.estimated_round_trip_cost_bps(sh)));

            if let Some(b) = data.bar(sh) {
                let bo = Object::new();
                set_prop(&bo, "symbol", &JsValue::from_str(&b.symbol));
                set_prop(
                    &bo,
                    "timestampNs",
                    &JsValue::from_f64(b.timestamp_ns as f64),
                );
                set_prop(&bo, "open", &JsValue::from_f64(b.open));
                set_prop(&bo, "high", &JsValue::from_f64(b.high));
                set_prop(&bo, "low", &JsValue::from_f64(b.low));
                set_prop(&bo, "close", &JsValue::from_f64(b.close));
                set_prop(&bo, "volume", &JsValue::from_f64(b.volume));
                bars_arr.push(&bo);
            } else {
                bars_arr.push(&JsValue::NULL);
            }

            let q = data.bbo(sh);
            let qo = Object::new();
            set_prop(&qo, "bid", &JsValue::from_f64(q.bid));
            set_prop(&qo, "ask", &JsValue::from_f64(q.ask));
            set_prop(&qo, "mid", &JsValue::from_f64(q.mid));
            set_prop(&qo, "microprice", &JsValue::from_f64(q.microprice));
            set_prop(&qo, "bidQty", &JsValue::from_f64(q.bid_qty as f64));
            set_prop(&qo, "askQty", &JsValue::from_f64(q.ask_qty as f64));
            set_prop(&qo, "imbalance", &JsValue::from_f64(q.imbalance));
            set_prop(&qo, "spreadBps", &JsValue::from_f64(q.spread_bps));
            bbos_arr.push(&qo);

            if let Some(f) = data.fundamental(sh) {
                let fo = Object::new();
                set_prop(&fo, "symbol", &JsValue::from_str(&f.symbol));
                set_prop(&fo, "eps", &JsValue::from_f64(f.eps));
                set_prop(&fo, "peRatio", &JsValue::from_f64(f.pe_ratio));
                set_prop(&fo, "roe", &JsValue::from_f64(f.roe));
                set_prop(&fo, "epsGrowthYoy", &JsValue::from_f64(f.eps_growth_yoy));
                set_prop(&fo, "marketCapUsd", &JsValue::from_f64(f.market_cap_usd));
                set_prop(&fo, "dividendYield", &JsValue::from_f64(f.dividend_yield));
                funds_arr.push(&fo);
            } else {
                funds_arr.push(&JsValue::NULL);
            }
        }
        set_prop(&state, "closes", &closes_arr);
        set_prop(&state, "bars", &bars_arr);
        set_prop(&state, "bbos", &bbos_arr);
        set_prop(&state, "fundamentals", &funds_arr);
        set_prop(&state, "positionLots", &lots_arr);
        set_prop(&state, "positionWeights", &weights_arr);
        set_prop(&state, "roundTripCostsBps", &costs_arr);
        set_prop(&state, "indicators", &self.snapshot_indicators());

        // Precompute optimizePortfolio helper closure on `state` so JS `ctx.optimizePortfolio(...)`
        // queries exact Rust weights synchronously without extra copying unless called!
        let hist = ctx.history_closes().to_vec();
        let opt_closure = Closure::<dyn Fn(Array, String, String, usize) -> Array>::new(
            move |idxs: Array, opt_s: String, cov_s: String, lb: usize| -> Array {
                let shs: Vec<SymbolHandle> = idxs
                    .iter()
                    .filter_map(|v| v.as_f64().map(|n| SymbolHandle(n as usize)))
                    .collect();
                let weights = compute_script_portfolio_weights(
                    &hist,
                    &shs,
                    parse_js_optimizer(Some(&opt_s)),
                    parse_js_covariance(Some(&cov_s)),
                    lb,
                );
                let out = Array::new();
                for (sh, w) in weights {
                    let pair = Array::new();
                    pair.push(&JsValue::from_f64(sh.0 as f64));
                    pair.push(&JsValue::from_f64(w));
                    out.push(&pair);
                }
                out
            },
        );
        set_prop(&state, "optimizeFn", opt_closure.as_ref());

        match self.on_data.call1(&JsValue::NULL, &state) {
            Ok(cmds_val) => WasmScriptBridge::apply_js_commands(&cmds_val, ctx),
            Err(e) => {
                *self.callback_err.borrow_mut() = Some(e);
            }
        }
        drop(opt_closure);
    }

    fn on_end_of_algorithm(&mut self, ctx: &mut TradeContext<'_>) {
        if self.callback_err.borrow().is_some() {
            return;
        }
        if let Some(end_fn) = &self.on_end {
            let state = Object::new();
            set_prop(
                &state,
                "portfolioEquity",
                &JsValue::from_f64(ctx.portfolio_equity()),
            );
            set_prop(&state, "cash", &JsValue::from_f64(ctx.cash()));
            match end_fn.call1(&JsValue::NULL, &state) {
                Ok(cmds_val) => WasmScriptBridge::apply_js_commands(&cmds_val, ctx),
                Err(e) => {
                    *self.callback_err.borrow_mut() = Some(e);
                }
            }
        }
    }
}

/// Runs a JavaScript/TypeScript `Strategy` (`initialize` + `onData`) script inside Rust's
/// [`Runner::backtest`].
///
/// # Errors
///
/// Propagates `ValidationError` or any exception thrown inside the JavaScript callbacks.
#[wasm_bindgen(js_name = runStrategyScript)]
pub fn run_strategy_script(
    name: &str,
    on_init: &JsFunction,
    on_data: &JsFunction,
    on_end: Option<JsFunction>,
) -> Result<WasmScriptBacktestRun, JsValue> {
    let err_cell = Rc::new(RefCell::new(None));
    let mut bridge = WasmScriptBridge {
        name: if name.trim().is_empty() {
            String::from("CustomStrategy")
        } else {
            name.trim().to_owned()
        },
        on_init,
        on_data,
        on_end,
        symbols: Vec::new(),
        indicators: Vec::new(),
        callback_err: Rc::clone(&err_cell),
    };
    let out = Runner::backtest(&mut bridge);
    if let Some(err) = err_cell.borrow_mut().take() {
        return Err(err);
    }
    out.map(|inner| WasmScriptBacktestRun { inner })
        .map_err(to_wasm_err)
}
