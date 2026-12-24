//! Thin JavaScript and TypeScript `wasm-bindgen` bindings for **Stratyx** (`U7`).
//!
//! Exposes the full Tier-1 Practitioner Front Door (`Feed`, `Universe`, `WalkForwardRun`,
//! `BasketExecutionRun`, `TcaRun`, `Report`, `datasets`) plus Tier-2 quantitative kernels
//! (Johansen VECM cointegration, Hawkes MLE calibration, American BAW options, SVI smile
//! calibration, and institutional `PortfolioRiskMetrics`), attaching structured `.issues` arrays
//! onto thrown `ValidationError` JavaScript `Error` objects and transferring numerical trajectories
//! across the WASM boundary as typed `Float64Array` buffers.

use js_sys::{Array, Error as JsSysError, Float64Array, Function as JsFunction, Object, Reflect};
use stratyx::{
    BacktestRun, BasketExecutionRun, Error as StrxError, ExecMethod, ExecutionComparison, Feed,
    OrderMandate, ReplayRun, Report, ReportTheme, RiskPolicy, Show, StrategyComparison,
    StrategySpec, Tca, TcaRun, Universe, ValidationReport, WalkForwardRun,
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
use wasm_bindgen::prelude::*;

mod script_wasm;
pub use script_wasm::{WasmScriptBacktestRun, run_strategy_script};

pub(crate) fn set_prop(target: &Object, key: &str, val: &JsValue) {
    let _ = Reflect::set(target, &JsValue::from_str(key), val);
}

pub(crate) fn get_str_prop(obj: &JsValue, key: &str) -> Option<String> {
    Reflect::get(obj, &JsValue::from_str(key))
        .ok()
        .and_then(|v| v.as_string())
}

pub(crate) fn get_f64_prop(obj: &JsValue, key: &str) -> Option<f64> {
    Reflect::get(obj, &JsValue::from_str(key))
        .ok()
        .and_then(|v| v.as_f64())
}

pub(crate) fn get_bool_prop(obj: &JsValue, key: &str) -> bool {
    Reflect::get(obj, &JsValue::from_str(key))
        .ok()
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
}

struct WasmCallbackStrategy<'a> {
    on_bbo: &'a JsFunction,
    on_fill: Option<JsFunction>,
    symbol: SymbolId,
    price_scale: f64,
    inventory_lots: i64,
    order_sides: Vec<Side>,
    callback_err: Option<JsValue>,
}

impl EngineStrategy for WasmCallbackStrategy<'_> {
    fn on_book_top<C: StrategyContext>(&mut self, ctx: &mut C, _symbol: SymbolId, bbo: TopOfBook) {
        if self.callback_err.is_some() {
            return;
        }
        let ps = self.price_scale.max(1e-9);
        let bbo_obj = Object::new();
        set_prop(
            &bbo_obj,
            "bid",
            &JsValue::from_f64((bbo.bid.price.0 as f64) / ps),
        );
        set_prop(
            &bbo_obj,
            "ask",
            &JsValue::from_f64((bbo.ask.price.0 as f64) / ps),
        );
        set_prop(&bbo_obj, "mid", &JsValue::from_f64(bbo.mid_ticks() / ps));
        set_prop(
            &bbo_obj,
            "microprice",
            &JsValue::from_f64(bbo.microprice_ticks() / ps),
        );
        set_prop(
            &bbo_obj,
            "bidTicks",
            &JsValue::from_f64(bbo.bid.price.0 as f64),
        );
        set_prop(
            &bbo_obj,
            "askTicks",
            &JsValue::from_f64(bbo.ask.price.0 as f64),
        );
        set_prop(
            &bbo_obj,
            "spreadTicks",
            &JsValue::from_f64(bbo.spread_ticks() as f64),
        );
        set_prop(
            &bbo_obj,
            "bidQty",
            &JsValue::from_f64(bbo.bid.total_qty.0 as f64),
        );
        set_prop(
            &bbo_obj,
            "askQty",
            &JsValue::from_f64(bbo.ask.total_qty.0 as f64),
        );
        set_prop(
            &bbo_obj,
            "imbalance",
            &JsValue::from_f64(bbo.queue_imbalance()),
        );
        set_prop(
            &bbo_obj,
            "timestampNs",
            &JsValue::from_f64(ctx.now_ns().0 as f64),
        );

        let res = self.on_bbo.call3(
            &JsValue::NULL,
            &bbo_obj,
            &JsValue::from_f64(self.inventory_lots as f64),
            &JsValue::from_f64(ctx.now_ns().0 as f64),
        );
        let cmds_val = match res {
            Ok(v) => v,
            Err(e) => {
                self.callback_err = Some(e);
                return;
            }
        };
        if !Array::is_array(&cmds_val) {
            return;
        }
        let arr = Array::from(&cmds_val);
        for item in arr.iter() {
            let Some(kind) = get_str_prop(&item, "kind") else {
                continue;
            };
            match kind.as_str() {
                "limit" => {
                    let side = if get_str_prop(&item, "side").as_deref() == Some("Sell") {
                        Side::Sell
                    } else {
                        Side::Buy
                    };
                    let price = get_f64_prop(&item, "price").unwrap_or(0.0);
                    let qty = get_f64_prop(&item, "qty").map_or(0, |q| q as i64);
                    if qty <= 0 || !price.is_finite() || price <= 0.0 {
                        continue;
                    }
                    let ticks = (price * self.price_scale).round() as i64;
                    let post_only = get_bool_prop(&item, "postOnly");
                    let post_only_slide = get_bool_prop(&item, "postOnlySlide");
                    let ioc = get_bool_prop(&item, "ioc");
                    self.order_sides.push(side);
                    ctx.submit_command(OrderCommand::Submit {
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
                "market" => {
                    let side = if get_str_prop(&item, "side").as_deref() == Some("Sell") {
                        Side::Sell
                    } else {
                        Side::Buy
                    };
                    let qty = get_f64_prop(&item, "qty").map_or(0, |q| q as i64);
                    if qty <= 0 {
                        continue;
                    }
                    self.order_sides.push(side);
                    ctx.submit_command(OrderCommand::Submit {
                        venue: VenueId(1),
                        symbol: self.symbol,
                        side,
                        order_type: OrderType::Market,
                        qty: LotQty(qty),
                        tif: TimeInForce::Ioc,
                        flags: OrderFlags::default(),
                    });
                }
                "cancel" => {
                    if let Some(id) = get_f64_prop(&item, "clientOrderId") {
                        ctx.submit_command(OrderCommand::Cancel {
                            client_order_id: ClientOrderId(id.max(0.0) as u64),
                        });
                    }
                }
                "cancelAll" => {
                    ctx.submit_command(OrderCommand::CancelAll {
                        symbol: Some(self.symbol),
                    });
                }
                _ => {}
            }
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

        if self.callback_err.is_none()
            && let Some(fill_fn) = &self.on_fill
        {
            let side_str = if side == Side::Buy { "Buy" } else { "Sell" };
            let px = (fill_price.0 as f64) / self.price_scale.max(1e-9);
            if let Err(e) = fill_fn.call4(
                &JsValue::NULL,
                &JsValue::from_f64(client_order_id.0 as f64),
                &JsValue::from_str(side_str),
                &JsValue::from_f64(px),
                &JsValue::from_f64(fill_qty.0 as f64),
            ) {
                self.callback_err = Some(e);
            }
        }
    }
}

fn validation_js_error(report: &ValidationReport) -> JsValue {
    let err = JsSysError::new(&report.to_string());
    err.set_name("ValidationError");
    let issues = Array::new();
    for issue in &report.issues {
        let item = Object::new();
        set_prop(&item, "path", &JsValue::from_str(&issue.path));
        set_prop(&item, "message", &JsValue::from_str(&issue.message));
        issues.push(&item);
    }
    set_prop(&err, "issues", &issues);
    err.into()
}

pub(crate) fn to_wasm_err(error: StrxError) -> JsValue {
    match error {
        StrxError::Validation(report) => validation_js_error(&report),
        other => JsSysError::new(&other.to_string()).into(),
    }
}

fn parse_wasm_json<T: serde::de::DeserializeOwned>(field: &str, raw: &str) -> Result<T, JsValue> {
    serde_json::from_str(raw).map_err(|e| to_wasm_err(StrxError::invalid(field, e.to_string())))
}

pub(crate) fn serialize_wasm_json<T: serde::Serialize>(val: &T) -> Result<String, JsValue> {
    serde_json::to_string(val)
        .map_err(|e| to_wasm_err(StrxError::invalid("json_serialize", e.to_string())))
}

/// Self-contained 80-column plain-text and light/dark HTML5 + inline-SVG tearsheet.
#[wasm_bindgen(js_name = Report)]
pub struct WasmReport {
    title_str: String,
    subtitle_str: String,
    blotter_text: String,
    html_body: String,
    json_body: String,
}

impl WasmReport {
    pub(crate) fn from_core(rep: &Report) -> Result<Self, JsValue> {
        Ok(Self {
            title_str: rep.title.clone(),
            subtitle_str: rep.meta.clone(),
            blotter_text: rep.to_text(),
            html_body: rep.to_html(),
            json_body: serialize_wasm_json(rep)?,
        })
    }
}

#[wasm_bindgen(js_class = Report)]
impl WasmReport {
    /// Report headline title.
    #[wasm_bindgen(getter)]
    #[must_use]
    pub fn title(&self) -> String {
        self.title_str.clone()
    }

    /// Report subtitle line.
    #[wasm_bindgen(getter)]
    #[must_use]
    pub fn subtitle(&self) -> String {
        self.subtitle_str.clone()
    }

    /// Deterministic 80-column ASCII desk blotter text.
    #[must_use]
    pub fn text(&self) -> String {
        self.blotter_text.clone()
    }

    /// Deterministic 80-column ASCII desk blotter text (`toText()` alias).
    #[wasm_bindgen(js_name = toText)]
    #[must_use]
    pub fn to_text(&self) -> String {
        self.blotter_text.clone()
    }

    /// Self-contained HTML5 + inline-SVG tearsheet document.
    #[wasm_bindgen(js_name = toHtml)]
    #[must_use]
    pub fn to_html(&self) -> String {
        self.html_body.clone()
    }

    /// Alias for `toHtml()`.
    #[must_use]
    pub fn html(&self) -> String {
        self.html_body.clone()
    }

    /// Structured `Report` JSON model.
    #[wasm_bindgen(js_name = toJson)]
    #[must_use]
    pub fn to_json(&self) -> String {
        self.json_body.clone()
    }
}

/// Queue-aware L3 strategy replay output with typed `Float64Array` trajectories.
#[wasm_bindgen(js_name = ReplayRun)]
pub struct WasmReplayRun {
    inner: ReplayRun,
}

#[wasm_bindgen(js_class = ReplayRun)]
impl WasmReplayRun {
    /// Realized + mark-to-mid net PnL in quote currency.
    #[wasm_bindgen(js_name = netPnlCash)]
    #[must_use]
    pub fn net_pnl_cash(&self) -> f64 {
        self.inner.results.net_pnl_cash
    }

    /// Total fills executed (`u32` view).
    #[wasm_bindgen(js_name = fillCount)]
    #[must_use]
    pub fn fill_count(&self) -> u32 {
        self.inner.results.fill_count as u32
    }

    /// Passive Maker fill share in `[0, 1]`.
    #[wasm_bindgen(js_name = makerFillRatio)]
    #[must_use]
    pub fn maker_fill_ratio(&self) -> f64 {
        self.inner.results.maker_fill_ratio
    }

    /// Ending signed inventory in lots.
    #[wasm_bindgen(js_name = finalInventoryLots)]
    #[must_use]
    pub fn final_inventory_lots(&self) -> f64 {
        self.inner.results.final_inventory_lots as f64
    }

    /// Count of simulated in-flight cancel-reject latency races (`u32` view).
    #[wasm_bindgen(js_name = cancelRejectRaces)]
    #[must_use]
    pub fn cancel_reject_races(&self) -> u32 {
        self.inner.results.cancel_reject_races as u32
    }

    /// Mid-price trajectory as a typed `Float64Array`.
    #[wasm_bindgen(js_name = midPriceArray)]
    #[must_use]
    pub fn mid_price_array(&self) -> Float64Array {
        Float64Array::from(self.inner.results.mid_price_series.as_slice())
    }

    /// Inventory trajectory as a typed `Float64Array`.
    #[wasm_bindgen(js_name = inventoryArray)]
    #[must_use]
    pub fn inventory_array(&self) -> Float64Array {
        Float64Array::from(self.inner.results.inventory_series.as_slice())
    }

    /// Full `ReplayMetrics` serialized as JSON.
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

    /// 80-column ASCII blotter text.
    #[must_use]
    pub fn text(&self) -> String {
        self.inner.to_text()
    }

    /// 80-column ASCII blotter text (`toText()` alias).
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

/// Multi-algorithm optimal execution frontier comparison output.
#[wasm_bindgen(js_name = ExecutionComparison)]
pub struct WasmExecutionComparison {
    inner: ExecutionComparison,
}

#[wasm_bindgen(js_class = ExecutionComparison)]
impl WasmExecutionComparison {
    /// Number of compared execution algorithms.
    #[wasm_bindgen(js_name = trajectoryCount)]
    #[must_use]
    pub fn trajectory_count(&self) -> usize {
        self.inner.trajectories.len()
    }

    /// Remaining parent inventory trajectory $x(t)$ for algorithm `index` as a `Float64Array`.
    #[wasm_bindgen(js_name = trajectoryInventoryArray)]
    #[must_use]
    pub fn trajectory_inventory_array(&self, index: usize) -> Float64Array {
        match self.inner.trajectories.get(index) {
            Some(t) => Float64Array::from(t.remaining_inventory.as_slice()),
            None => Float64Array::new_with_length(0),
        }
    }

    /// JSON array of all [`stratyx::MethodTrajectoryResult`] objects.
    ///
    /// # Errors
    ///
    /// Throws if JSON serialization fails.
    #[wasm_bindgen(js_name = trajectoriesJson)]
    pub fn trajectories_json(&self) -> Result<String, JsValue> {
        serialize_wasm_json(&self.inner.trajectories)
    }

    /// Structured [`WasmReport`] tearsheet.
    ///
    /// # Errors
    ///
    /// Throws if report JSON serialization fails.
    pub fn report(&self) -> Result<WasmReport, JsValue> {
        WasmReport::from_core(&self.inner.report)
    }

    /// 80-column ASCII blotter text.
    #[must_use]
    pub fn text(&self) -> String {
        self.inner.to_text()
    }

    /// 80-column ASCII blotter text (`toText()` alias).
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

/// Coupled Multi-Asset Cross-Impact Matrix Almgren–Chriss basket execution output.
#[wasm_bindgen(js_name = BasketExecutionRun)]
pub struct WasmBasketExecutionRun {
    inner: BasketExecutionRun,
}

#[wasm_bindgen(js_class = BasketExecutionRun)]
impl WasmBasketExecutionRun {
    /// Number of coupled basket assets (`N`).
    #[wasm_bindgen(js_name = nAssets)]
    #[must_use]
    pub fn n_assets(&self) -> usize {
        self.inner.schedule.n_assets
    }

    /// Number of discrete execution intervals (`K`).
    #[must_use]
    pub fn steps(&self) -> usize {
        self.inner.schedule.steps
    }

    /// Expected total temporary + permanent market impact cost.
    #[wasm_bindgen(js_name = expectedImpactCost)]
    #[must_use]
    pub fn expected_impact_cost(&self) -> f64 {
        self.inner.schedule.expected_impact_cost
    }

    /// Execution PnL variance across the horizon.
    #[wasm_bindgen(js_name = executionVariance)]
    #[must_use]
    pub fn execution_variance(&self) -> f64 {
        self.inner.schedule.execution_variance
    }

    /// Row-major `(steps + 1) * n_assets` remaining inventory matrix as `Float64Array`.
    #[wasm_bindgen(js_name = inventoryMatrixArray)]
    #[must_use]
    pub fn inventory_matrix_array(&self) -> Float64Array {
        Float64Array::from(self.inner.schedule.inventory_matrix.as_slice())
    }

    /// Row-major `steps * n_assets` per-step trade slice matrix as `Float64Array`.
    #[wasm_bindgen(js_name = tradeListMatrixArray)]
    #[must_use]
    pub fn trade_list_matrix_array(&self) -> Float64Array {
        Float64Array::from(self.inner.schedule.trade_list_matrix.as_slice())
    }

    /// Structured [`WasmReport`] tearsheet.
    ///
    /// # Errors
    ///
    /// Throws if report JSON serialization fails.
    pub fn report(&self) -> Result<WasmReport, JsValue> {
        WasmReport::from_core(&self.inner.report)
    }

    /// 80-column ASCII blotter text.
    #[must_use]
    pub fn text(&self) -> String {
        self.inner.to_text()
    }

    /// 80-column ASCII blotter text (`toText()` alias).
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

/// Single-instrument L3 / DBN / Bar feed compiled to WebAssembly.
#[wasm_bindgen(js_name = Feed)]
pub struct WasmFeed {
    inner: Feed,
}

#[wasm_bindgen(js_class = Feed)]
impl WasmFeed {
    /// Parses a validated L3 event stream CSV (`ts_ns,action,symbol,order_id,side,price,qty`).
    ///
    /// # Errors
    ///
    /// Throws `ValidationError` (with `.issues`) if any row is malformed.
    #[wasm_bindgen(js_name = fromL3Csv)]
    pub fn from_l3_csv(csv_text: &str, price_scale: f64) -> Result<Self, JsValue> {
        Feed::from_l3_csv(csv_text, price_scale)
            .map(|inner| Self { inner })
            .map_err(to_wasm_err)
    }

    /// Synthesizes a replayable top-of-book event stream from OHLCV bar CSV text.
    ///
    /// # Errors
    ///
    /// Throws `ValidationError` (with `.issues`) if any row is malformed.
    #[wasm_bindgen(js_name = fromBarsCsv)]
    pub fn from_bars_csv(csv_text: &str, price_scale: f64) -> Result<Self, JsValue> {
        Feed::from_bars_csv(csv_text, price_scale)
            .map(|inner| Self { inner })
            .map_err(to_wasm_err)
    }

    /// Decodes a 48-byte-record `Databento DBN` binary MBO buffer (`Uint8Array`).
    ///
    /// # Errors
    ///
    /// Throws `ValidationError` or decode error if truncated.
    #[wasm_bindgen(js_name = fromDbnBytes)]
    pub fn from_dbn_bytes(symbol: &str, raw_bytes: &[u8], tick_1e9: f64) -> Result<Self, JsValue> {
        let sym = SymbolId::new(symbol).map_err(to_wasm_err)?;
        Feed::from_dbn_bytes(sym, raw_bytes, tick_1e9 as i64)
            .map(|inner| Self { inner })
            .map_err(to_wasm_err)
    }

    /// Decodes a framed `Databento DBN v2` stream (`Mbo`, `Mbp1`, `Mbp10`, `Trades`, `Ohlcv`).
    ///
    /// # Errors
    ///
    /// Throws `ValidationError` or protocol decode error if malformed.
    #[wasm_bindgen(js_name = fromFramedDbn)]
    pub fn from_framed_dbn(
        fallback_symbol: &str,
        raw_bytes: &[u8],
        tick_1e9: f64,
    ) -> Result<Self, JsValue> {
        let sym = SymbolId::new(fallback_symbol).map_err(to_wasm_err)?;
        Feed::from_framed_dbn(sym, raw_bytes, tick_1e9 as i64)
            .map(|inner| Self { inner })
            .map_err(to_wasm_err)
    }

    /// Loads the compiled-in zero-I/O `AAPL` L3 equity feed dataset.
    ///
    /// # Errors
    ///
    /// Propagates dataset initialization errors.
    #[wasm_bindgen(js_name = datasetL3Equity)]
    pub fn dataset_l3_equity() -> Result<Self, JsValue> {
        datasets::l3_equity_feed()
            .map(|inner| Self { inner })
            .map_err(to_wasm_err)
    }

    /// Loads the compiled-in 24/7 `BTCUSDT` perpetual futures L3 MBO feed dataset.
    ///
    /// # Errors
    ///
    /// Propagates dataset initialization errors.
    #[wasm_bindgen(js_name = datasetL3CryptoPerp)]
    pub fn dataset_l3_crypto_perp() -> Result<Self, JsValue> {
        datasets::l3_crypto_perp_feed()
            .map(|inner| Self { inner })
            .map_err(to_wasm_err)
    }

    /// Loads the compiled-in `EURUSD` institutional FX ECN L3 MBO feed dataset.
    ///
    /// # Errors
    ///
    /// Propagates dataset initialization errors.
    #[wasm_bindgen(js_name = datasetL3FxSpot)]
    pub fn dataset_l3_fx_spot() -> Result<Self, JsValue> {
        datasets::l3_fx_spot_feed()
            .map(|inner| Self { inner })
            .map_err(to_wasm_err)
    }

    /// Feed symbol code.
    #[must_use]
    pub fn symbol(&self) -> String {
        self.inner.symbol().to_string()
    }

    /// Total normalized L3 book events loaded.
    #[wasm_bindgen(js_name = eventCount)]
    #[must_use]
    pub fn event_count(&self) -> usize {
        self.inner.events().len()
    }

    /// Resamples the feed into `Time`, `Tick`, `Volume`, `Dollar`, or `Imbalance` bars (JSON).
    ///
    /// # Errors
    ///
    /// Throws `ValidationError` if `bar_spec_json` is invalid.
    #[wasm_bindgen(js_name = resampleJson)]
    pub fn resample_json(&self, bar_spec_json: &str) -> Result<String, JsValue> {
        let spec: BarSpec = parse_wasm_json("bar_spec", bar_spec_json)?;
        let bars = self.inner.resample(spec);
        serialize_wasm_json(&bars)
    }

    /// Runs a queue-position-aware L3 strategy replay from a JSON `StrategySpec`.
    ///
    /// # Errors
    ///
    /// Throws `ValidationError` (with `.issues`) if `strategy_json` or `risk_json` is invalid.
    pub fn replay(
        &self,
        strategy_json: &str,
        risk_json: Option<String>,
    ) -> Result<WasmReplayRun, JsValue> {
        let strat: StrategySpec = parse_wasm_json("strategy_spec", strategy_json)?;
        let risk: RiskPolicy = match risk_json {
            Some(r) => parse_wasm_json("risk_policy", &r)?,
            None => RiskPolicy::institutional_default(),
        };
        self.inner
            .replay(strat)
            .risk_policy(risk)
            .build()
            .map(|inner| WasmReplayRun { inner })
            .map_err(to_wasm_err)
    }

    /// Replays a user-authored JavaScript/TypeScript event-driven strategy inside the exact L3
    /// FIFO queue-position simulator.
    ///
    /// # Errors
    ///
    /// Propagates `ValidationError` or any exception thrown inside the JavaScript callback.
    #[wasm_bindgen(js_name = replayCustom)]
    pub fn replay_custom(
        &self,
        name: &str,
        on_bbo: &JsFunction,
        on_fill: Option<JsFunction>,
        risk_json: Option<String>,
    ) -> Result<WasmReplayRun, JsValue> {
        let risk: RiskPolicy = match risk_json {
            Some(r) => parse_wasm_json("risk_policy", &r)?,
            None => RiskPolicy::institutional_default(),
        };
        let mut bridge = WasmCallbackStrategy {
            on_bbo,
            on_fill,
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
        out.map(|inner| WasmReplayRun { inner })
            .map_err(to_wasm_err)
    }

    /// Compares agency execution algorithms (`ExecMethod[]` JSON) against an `OrderMandate` JSON.
    ///
    /// # Errors
    ///
    /// Throws `ValidationError` if mandate or methods fail validation.
    #[wasm_bindgen(js_name = compareExecution)]
    pub fn compare_execution(
        &self,
        mandate_json: &str,
        methods_json: &str,
    ) -> Result<WasmExecutionComparison, JsValue> {
        let mandate: OrderMandate = parse_wasm_json("order_mandate", mandate_json)?;
        let methods: Vec<ExecMethod> = parse_wasm_json("exec_methods", methods_json)?;
        self.inner
            .compare_execution(&mandate, &methods)
            .map(|inner| WasmExecutionComparison { inner })
            .map_err(to_wasm_err)
    }
}

/// Vectorised multi-asset backtest output with `Float64Array` equity & return buffers.
#[wasm_bindgen(js_name = BacktestRun)]
pub struct WasmBacktestRun {
    inner: BacktestRun,
}

#[wasm_bindgen(js_class = BacktestRun)]
impl WasmBacktestRun {
    /// Annualized net Sharpe ratio.
    #[wasm_bindgen(js_name = annualizedSharpe)]
    #[must_use]
    pub fn annualized_sharpe(&self) -> f64 {
        self.inner.results.annualized_sharpe
    }

    /// Bailey–López de Prado Probabilistic Sharpe Ratio (`PSR`) in `[0, 1]`.
    #[wasm_bindgen(js_name = probabilisticSharpeProb)]
    #[must_use]
    pub fn probabilistic_sharpe_prob(&self) -> f64 {
        self.inner.results.probabilistic_sharpe_prob
    }

    /// Peak-to-trough percentage drawdown.
    #[wasm_bindgen(js_name = maxDrawdownPct)]
    #[must_use]
    pub fn max_drawdown_pct(&self) -> f64 {
        self.inner.results.max_drawdown_pct
    }

    /// Ending portfolio equity.
    #[wasm_bindgen(js_name = finalEquity)]
    #[must_use]
    pub fn final_equity(&self) -> f64 {
        self.inner.results.final_equity
    }

    /// Total transaction and square-root market impact costs in cash.
    #[wasm_bindgen(js_name = totalCostCash)]
    #[must_use]
    pub fn total_cost_cash(&self) -> f64 {
        self.inner.results.total_cost_cash
    }

    /// Portfolio equity curve as a typed `Float64Array`.
    #[wasm_bindgen(js_name = equityCurveArray)]
    #[must_use]
    pub fn equity_curve_array(&self) -> Float64Array {
        Float64Array::from(self.inner.results.equity_curve.as_slice())
    }

    /// Net period returns as a typed `Float64Array`.
    #[wasm_bindgen(js_name = netReturnsArray)]
    #[must_use]
    pub fn net_returns_array(&self) -> Float64Array {
        Float64Array::from(self.inner.results.net_returns.as_slice())
    }

    /// Full `BacktestMetrics` serialized as JSON.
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

    /// Self-contained HTML5 + inline-SVG tearsheet.
    #[wasm_bindgen(js_name = toHtml)]
    #[must_use]
    pub fn to_html(&self) -> String {
        self.inner.to_html()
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
}

/// Multi-strategy tournament output with `DSR` and `CSCV / PBO` overfitting diagnostics.
#[wasm_bindgen(js_name = StrategyComparison)]
pub struct WasmStrategyComparison {
    inner: StrategyComparison,
}

#[wasm_bindgen(js_class = StrategyComparison)]
impl WasmStrategyComparison {
    /// Combinatorially Symmetric Cross-Validation (`CSCV`) Probability of Backtest Overfitting (`PBO`),
    /// or `-1.0` when fewer than 2 trials were compared.
    #[must_use]
    pub fn pbo(&self) -> f64 {
        self.inner.cscv_pbo.as_ref().map_or(-1.0, |c| c.pbo)
    }

    /// Candidate metrics array serialized as JSON.
    ///
    /// # Errors
    ///
    /// Throws if JSON serialization fails.
    #[wasm_bindgen(js_name = candidatesJson)]
    pub fn candidates_json(&self) -> Result<String, JsValue> {
        serialize_wasm_json(&self.inner.candidates)
    }

    /// `CscvPboResult` diagnostics serialized as JSON.
    ///
    /// # Errors
    ///
    /// Throws if JSON serialization fails.
    #[wasm_bindgen(js_name = cscvJson)]
    pub fn cscv_json(&self) -> Result<String, JsValue> {
        serialize_wasm_json(&self.inner.cscv_pbo)
    }

    /// Structured [`WasmReport`] tearsheet.
    ///
    /// # Errors
    ///
    /// Throws if report JSON serialization fails.
    pub fn report(&self) -> Result<WasmReport, JsValue> {
        WasmReport::from_core(&self.inner.report)
    }

    /// Self-contained HTML5 + inline-SVG tearsheet.
    #[wasm_bindgen(js_name = toHtml)]
    #[must_use]
    pub fn to_html(&self) -> String {
        self.inner.to_html()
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
}

/// Out-of-sample Walk-Forward or Holdout validation output in WebAssembly.
#[wasm_bindgen(js_name = WalkForwardRun)]
pub struct WasmWalkForwardRun {
    inner: WalkForwardRun,
}

#[wasm_bindgen(js_class = WalkForwardRun)]
impl WasmWalkForwardRun {
    /// Stitched Out-of-Sample (`OOS`) annualized Sharpe ratio.
    #[wasm_bindgen(js_name = oosSharpe)]
    #[must_use]
    pub fn oos_sharpe(&self) -> f64 {
        self.inner.validation.oos_sharpe
    }

    /// Mean In-Sample (`IS`) fold annualized Sharpe ratio.
    #[wasm_bindgen(js_name = meanIsSharpe)]
    #[must_use]
    pub fn mean_is_sharpe(&self) -> f64 {
        self.inner.validation.mean_is_sharpe
    }

    /// Out-of-sample Sharpe retention ratio (`OOS / IS`).
    #[wasm_bindgen(js_name = sharpeRetentionRatio)]
    #[must_use]
    pub fn sharpe_retention_ratio(&self) -> f64 {
        self.inner.validation.sharpe_retention_ratio
    }

    /// Stitched out-of-sample equity curve as a typed `Float64Array`.
    #[wasm_bindgen(js_name = oosEquityCurveArray)]
    #[must_use]
    pub fn oos_equity_curve_array(&self) -> Float64Array {
        Float64Array::from(self.inner.validation.oos_result.equity_curve.as_slice())
    }

    /// Fold-by-fold diagnostics serialized as JSON.
    ///
    /// # Errors
    ///
    /// Throws if JSON serialization fails.
    #[wasm_bindgen(js_name = foldsJson)]
    pub fn folds_json(&self) -> Result<String, JsValue> {
        serialize_wasm_json(&self.inner.validation.folds)
    }

    /// Structured [`WasmReport`] tearsheet.
    ///
    /// # Errors
    ///
    /// Throws if report JSON serialization fails.
    pub fn report(&self) -> Result<WasmReport, JsValue> {
        WasmReport::from_core(&self.inner.report)
    }

    /// Self-contained HTML5 + inline-SVG tearsheet.
    #[wasm_bindgen(js_name = toHtml)]
    #[must_use]
    pub fn to_html(&self) -> String {
        self.inner.to_html()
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
}

/// Multi-asset OHLCV & Point-in-Time (`PIT`) fundamental research universe in WebAssembly.
#[wasm_bindgen(js_name = Universe)]
pub struct WasmUniverse {
    inner: Universe,
}

#[wasm_bindgen(js_class = Universe)]
impl WasmUniverse {
    /// Builds a [`WasmUniverse`] from OHLCV CSV text and optional PIT fundamentals CSV text.
    ///
    /// # Errors
    ///
    /// Throws `ValidationError` (with `.issues`) if any bar or fundamental row fails validation.
    #[wasm_bindgen(js_name = fromBarsCsv)]
    pub fn from_bars_csv(
        bars_csv: &str,
        price_scale: f64,
        fundamentals_csv: Option<String>,
        benchmark_bars_csv: Option<String>,
    ) -> Result<Self, JsValue> {
        let mut builder = Universe::builder().bars_csv(bars_csv, price_scale);
        if let Some(f) = fundamentals_csv {
            builder = builder.fundamentals_csv(&f);
        }
        if let Some(bm) = benchmark_bars_csv {
            builder = builder.benchmark_bars_csv(&bm, price_scale);
        }
        builder
            .build()
            .map(|inner| Self { inner })
            .map_err(to_wasm_err)
    }

    /// Loads the compiled-in 4-asset (`AAPL`, `MSFT`, `NVDA`, `SPY`) + PIT `eps` universe.
    ///
    /// # Errors
    ///
    /// Propagates dataset initialization errors.
    #[wasm_bindgen(js_name = datasetMultiAsset)]
    pub fn dataset_multi_asset() -> Result<Self, JsValue> {
        datasets::multi_asset_universe()
            .map(|inner| Self { inner })
            .map_err(to_wasm_err)
    }

    /// Loads the compiled-in 5-product Macro CTA Futures universe (`ES`, `ZN`, `E6`, `GC`, `CL`).
    ///
    /// # Errors
    ///
    /// Propagates dataset initialization errors.
    #[wasm_bindgen(js_name = datasetMacroFutures)]
    pub fn dataset_macro_futures() -> Result<Self, JsValue> {
        datasets::multi_asset_macro_futures_universe()
            .map(|inner| Self { inner })
            .map_err(to_wasm_err)
    }

    /// Loads the compiled-in Rates & Corporate Credit Relative-Value universe.
    ///
    /// # Errors
    ///
    /// Propagates dataset initialization errors.
    #[wasm_bindgen(js_name = datasetRatesCreditRv)]
    pub fn dataset_rates_credit_rv() -> Result<Self, JsValue> {
        datasets::rates_credit_rv_universe()
            .map(|inner| Self { inner })
            .map_err(to_wasm_err)
    }

    /// Aligned symbol codes serialized as a JSON string array.
    ///
    /// # Errors
    ///
    /// Throws if JSON serialization fails.
    #[wasm_bindgen(js_name = symbolsJson)]
    pub fn symbols_json(&self) -> Result<String, JsValue> {
        let syms: Vec<String> = self
            .inner
            .symbols()
            .iter()
            .map(ToString::to_string)
            .collect();
        serialize_wasm_json(&syms)
    }

    /// Registered external market benchmark names serialized as a JSON string array.
    ///
    /// # Errors
    ///
    /// Throws if JSON serialization fails.
    #[wasm_bindgen(js_name = benchmarkNamesJson)]
    pub fn benchmark_names_json(&self) -> Result<String, JsValue> {
        let bms: Vec<&str> = self.inner.benchmark_names();
        serialize_wasm_json(&bms)
    }

    /// Number of aligned return periods (`T`).
    #[wasm_bindgen(js_name = nPeriods)]
    #[must_use]
    pub fn n_periods(&self) -> usize {
        self.inner.n_periods()
    }

    /// Row-major aligned close-price matrix (`(n_periods + 1) * n_assets`) as a `Float64Array`.
    #[wasm_bindgen(js_name = closePricesArray)]
    #[must_use]
    pub fn close_prices_array(&self) -> Float64Array {
        Float64Array::from(self.inner.close_prices())
    }

    /// Row-major aligned arithmetic return matrix (`n_periods * n_assets`) as a `Float64Array`.
    #[wasm_bindgen(js_name = periodReturnsArray)]
    #[must_use]
    pub fn period_returns_array(&self) -> Float64Array {
        Float64Array::from(self.inner.period_returns())
    }

    /// Chronological bar close timestamps in Unix nanoseconds (`n_periods + 1`) as a `Float64Array`.
    #[wasm_bindgen(js_name = closeTimestampsArray)]
    #[must_use]
    pub fn close_timestamps_array(&self) -> Float64Array {
        let ts: Vec<f64> = self
            .inner
            .close_timestamps()
            .iter()
            .map(|t| t.0 as f64)
            .collect();
        Float64Array::from(ts.as_slice())
    }

    /// Queries a look-ahead-safe Point-in-Time fundamental metric (`known_at_ns <= as_of_ns`).
    ///
    /// # Errors
    ///
    /// Throws `ValidationError` if `symbol` is invalid.
    #[wasm_bindgen(js_name = fundamentalAsOf)]
    pub fn fundamental_as_of(
        &self,
        symbol: &str,
        metric: &str,
        as_of_ns: f64,
    ) -> Result<Option<f64>, JsValue> {
        let sym = SymbolId::new(symbol).map_err(to_wasm_err)?;
        Ok(self
            .inner
            .fundamental_as_of(sym, metric, UnixNanos(as_of_ns.max(0.0) as u64)))
    }

    /// Runs a single-strategy vectorised backtest with square-root impact.
    ///
    /// # Errors
    ///
    /// Throws `ValidationError` if `strategy_json` is invalid.
    pub fn backtest(
        &self,
        strategy_json: &str,
        initial_equity: f64,
        periods_per_year: f64,
        benchmark_json: Option<String>,
    ) -> Result<WasmBacktestRun, JsValue> {
        let strat: StrategySpec = parse_wasm_json("strategy_spec", strategy_json)?;
        let mut b = self
            .inner
            .backtest(strat)
            .initial_equity(initial_equity)
            .periods_per_year(periods_per_year);
        if let Some(bm_raw) = benchmark_json {
            let bm: stratyx::BenchmarkSpec = parse_wasm_json("benchmark", &bm_raw)?;
            b = b.benchmark_spec(Some(bm));
        }
        b.build()
            .map(|inner| WasmBacktestRun { inner })
            .map_err(to_wasm_err)
    }

    /// Runs a vectorised multi-asset backtest directly from a row-major (`n_periods * n_assets`)
    /// `Float64Array` target weight buffer.
    ///
    /// # Errors
    ///
    /// Throws `ValidationError` if `name` is empty, `weights` has invalid length, or contains non-finite numbers.
    #[wasm_bindgen(js_name = backtestWeights)]
    pub fn backtest_weights(
        &self,
        name: &str,
        weights: &[f64],
        initial_equity: f64,
        periods_per_year: f64,
        benchmark_json: Option<String>,
    ) -> Result<WasmBacktestRun, JsValue> {
        let mut builder = self
            .inner
            .backtest_weights(name, weights.to_vec())
            .map_err(to_wasm_err)?
            .initial_equity(initial_equity)
            .periods_per_year(periods_per_year);
        if let Some(bm_raw) = benchmark_json {
            let bm: stratyx::BenchmarkSpec = parse_wasm_json("benchmark", &bm_raw)?;
            builder = builder.benchmark_spec(Some(bm));
        }
        builder
            .build()
            .map(|inner| WasmBacktestRun { inner })
            .map_err(to_wasm_err)
    }

    /// Evaluates a multi-strategy tournament (`[[label, StrategySpec], ...]` JSON) with `DSR` & `CSCV/PBO`.
    ///
    /// # Errors
    ///
    /// Throws `ValidationError` if `candidates_json` is invalid.
    pub fn compare(&self, candidates_json: &str) -> Result<WasmStrategyComparison, JsValue> {
        let parsed: Vec<(String, StrategySpec)> = parse_wasm_json("candidates", candidates_json)?;
        let refs: Vec<(&str, StrategySpec)> = parsed
            .iter()
            .map(|(l, s)| (l.as_str(), s.clone()))
            .collect();
        self.inner
            .compare(&refs)
            .map(|inner| WasmStrategyComparison { inner })
            .map_err(to_wasm_err)
    }

    /// Runs Out-of-Sample Holdout, Rolling Walk-Forward, or Anchored Walk-Forward validation.
    ///
    /// # Errors
    ///
    /// Throws `ValidationError` if `mode_json` or `candidates_json` fails validation.
    #[wasm_bindgen(js_name = walkForward)]
    pub fn walk_forward(
        &self,
        mode_json: &str,
        candidates_json: &str,
    ) -> Result<WasmWalkForwardRun, JsValue> {
        let mode: ValidationSplitMode = parse_wasm_json("validation_mode", mode_json)?;
        let parsed: Vec<(String, StrategySpec)> = parse_wasm_json("candidates", candidates_json)?;
        let refs: Vec<(&str, StrategySpec)> = parsed
            .iter()
            .map(|(l, s)| (l.as_str(), s.clone()))
            .collect();
        self.inner
            .walk_forward(mode, &refs)
            .map(|inner| WasmWalkForwardRun { inner })
            .map_err(to_wasm_err)
    }
}

/// Post-trade TCA audit output in WebAssembly.
#[wasm_bindgen(js_name = TcaRun)]
pub struct WasmTcaRun {
    inner: TcaRun,
}

#[wasm_bindgen(js_class = TcaRun)]
impl WasmTcaRun {
    /// Total Implementation Shortfall in basis points.
    #[wasm_bindgen(js_name = totalShortfallBps)]
    #[must_use]
    pub fn total_shortfall_bps(&self) -> f64 {
        self.inner.shortfall.total_shortfall_bps
    }

    /// Total Implementation Shortfall in quote currency.
    #[wasm_bindgen(js_name = totalShortfallCash)]
    #[must_use]
    pub fn total_shortfall_cash(&self) -> f64 {
        self.inner.shortfall.total_shortfall_cash
    }

    /// Perold 4-part Implementation Shortfall breakdown serialized as JSON.
    ///
    /// # Errors
    ///
    /// Throws if JSON serialization fails.
    #[wasm_bindgen(js_name = shortfallJson)]
    pub fn shortfall_json(&self) -> Result<String, JsValue> {
        serialize_wasm_json(&self.inner.shortfall)
    }

    /// Venue scorecards serialized as JSON.
    ///
    /// # Errors
    ///
    /// Throws if JSON serialization fails.
    #[wasm_bindgen(js_name = venueScorecardsJson)]
    pub fn venue_scorecards_json(&self) -> Result<String, JsValue> {
        serialize_wasm_json(&self.inner.venue_scorecards)
    }

    /// Structured [`WasmReport`] tearsheet.
    ///
    /// # Errors
    ///
    /// Throws if report JSON serialization fails.
    pub fn report(&self) -> Result<WasmReport, JsValue> {
        WasmReport::from_core(&self.inner.report)
    }

    /// Self-contained HTML5 + inline-SVG tearsheet.
    #[wasm_bindgen(js_name = toHtml)]
    #[must_use]
    pub fn to_html(&self) -> String {
        self.inner.to_html()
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
}

/// Returns the compiled Stratyx engine semantic version.
#[wasm_bindgen]
#[must_use]
pub fn version() -> String {
    core_version().to_owned()
}

/// Loads a raw compiled-in CSV fixture by filename (`"aapl_l3.csv"`, `"multi_venue_fills.csv"`,
/// `"multi_asset_bars.csv"`, `"pit_fundamentals.csv"`).
///
/// # Errors
///
/// Throws if `name` is unknown.
#[wasm_bindgen(js_name = datasetFile)]
pub fn dataset_file(name: &str) -> Result<String, JsValue> {
    datasets::file(name)
        .map(ToOwned::to_owned)
        .map_err(to_wasm_err)
}

/// Returns the compiled-in `50,000`-share `AAPL` execution mandate as JSON.
///
/// # Errors
///
/// Throws if serialization fails.
#[wasm_bindgen(js_name = datasetExecutionMandateJson)]
pub fn dataset_execution_mandate_json() -> Result<String, JsValue> {
    let m = datasets::execution_mandate().map_err(to_wasm_err)?;
    serialize_wasm_json(&m)
}

/// Evaluates the compiled-in multi-venue post-trade TCA dataset.
///
/// # Errors
///
/// Throws on validation error.
#[wasm_bindgen(js_name = datasetSampleTca)]
pub fn dataset_sample_tca() -> Result<WasmTcaRun, JsValue> {
    datasets::sample_fills_tca()
        .map(|inner| WasmTcaRun { inner })
        .map_err(to_wasm_err)
}

/// Evaluates post-trade Perold TCA & venue scorecards from a fills CSV string.
///
/// # Errors
///
/// Throws `ValidationError` (with `.issues`) if any CSV row is invalid.
#[wasm_bindgen(js_name = evaluateFillsTcaCsv)]
pub fn evaluate_fills_tca_csv(csv_text: &str) -> Result<WasmTcaRun, JsValue> {
    Tca::from_fills_csv(csv_text)
        .and_then(Tca::build)
        .map(|inner| WasmTcaRun { inner })
        .map_err(to_wasm_err)
}

/// Evaluates Perold 4-part Implementation Shortfall TCA from a JSON request string.
///
/// # Errors
///
/// Throws a JavaScript `ValidationError` (with `.issues`) if inputs are invalid.
#[wasm_bindgen(js_name = evaluateTcaJson)]
pub fn evaluate_tca_json(request_json: &str) -> Result<String, JsValue> {
    core_evaluate_tca_json(request_json).map_err(to_wasm_err)
}

/// Solves a coupled Multi-Asset Cross-Impact Matrix Almgren–Chriss basket liquidation schedule.
///
/// # Errors
///
/// Throws `ValidationError` if `symbols_json` or `spec_json` fails validation.
#[wasm_bindgen(js_name = solveBasketExecution)]
pub fn solve_basket_execution(
    symbols_json: &str,
    spec_json: &str,
) -> Result<WasmBasketExecutionRun, JsValue> {
    let symbols: Vec<String> = parse_wasm_json("symbols", symbols_json)?;
    let spec: MultiAssetAcSpec = parse_wasm_json("basket_spec", spec_json)?;
    let refs: Vec<&str> = symbols.iter().map(String::as_str).collect();
    OrderMandate::solve_basket(&refs, &spec)
        .map(|inner| WasmBasketExecutionRun { inner })
        .map_err(to_wasm_err)
}

/// Computes an Almgren–Chriss hyperbolic execution inventory schedule into a `Float64Array`.
///
/// # Errors
///
/// Throws a JavaScript `ValidationError` if schedule parameters are invalid.
#[wasm_bindgen(js_name = almgrenChrissSchedule)]
pub fn almgren_chriss_schedule(
    initial_qty: f64,
    horizon_sec: f64,
    steps: usize,
    volatility: f64,
    temp_impact_eta: f64,
    risk_aversion: f64,
) -> Result<Float64Array, JsValue> {
    let path = almgren_chriss_inventory_schedule(
        initial_qty,
        horizon_sec,
        steps,
        volatility,
        temp_impact_eta,
        risk_aversion,
    )
    .map_err(to_wasm_err)?;
    Ok(Float64Array::from(path.as_slice()))
}

/// Fits a Johansen VECM cointegrating basket across `n_assets >= 2` series (`n_periods * n_assets` row-major).
///
/// # Errors
///
/// Throws `ValidationError` if dimensions or covariance rank are invalid.
#[wasm_bindgen(js_name = fitJohansenJson)]
pub fn fit_johansen_json(
    n_periods: usize,
    n_assets: usize,
    series: &[f64],
    ar_diff_lags: usize,
) -> Result<String, JsValue> {
    let fit = fit_johansen_cointegration(n_periods, n_assets, series, ar_diff_lags)
        .map_err(to_wasm_err)?;
    serialize_wasm_json(&fit)
}

/// Fits a univariate exponential Hawkes self-exciting process via exact Ozaki $O(N)$ MLE from event timestamps in seconds.
///
/// # Errors
///
/// Throws `ValidationError` if timestamps are not strictly increasing or too few.
#[wasm_bindgen(js_name = fitHawkesJson)]
pub fn fit_hawkes_json(timestamps_sec: &[f64]) -> Result<String, JsValue> {
    let mut nanos = Vec::with_capacity(timestamps_sec.len());
    for &t in timestamps_sec {
        if !t.is_finite() || t < 0.0 {
            return Err(to_wasm_err(StrxError::invalid(
                "timestamps_sec",
                "timestamps must be finite and non-negative",
            )));
        }
        nanos.push(UnixNanos((t * 1_000_000_000.0) as u64));
    }
    let fit = fit_hawkes_mle(&nanos).map_err(to_wasm_err)?;
    serialize_wasm_json(&fit)
}

/// Prices an American option via the Barone-Adesi & Whaley (1987) quadratic early-exercise approximation.
#[wasm_bindgen(js_name = americanOptionBaw)]
#[must_use]
pub fn american_option_baw(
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

/// Calibrates a Gatheral Raw-SVI smile from `[[strike_ticks, implied_vol], ...]` JSON and evaluates at `eval_strikes`.
///
/// # Errors
///
/// Throws `ValidationError` if smile quotes are invalid.
#[wasm_bindgen(js_name = calibrateSviSmileVols)]
pub fn calibrate_svi_smile_vols(
    forward_ticks: f64,
    time_to_expiry_years: f64,
    quotes_json: &str,
    eval_strikes: &[f64],
) -> Result<Float64Array, JsValue> {
    let quotes: Vec<(f64, f64)> = parse_wasm_json("strike_vol_quotes", quotes_json)?;
    let sym = SymbolId::new("OPT").map_err(to_wasm_err)?;
    let svi = SviSmileSurface::calibrate_from_chain(
        forward_ticks,
        UnixNanos(0),
        time_to_expiry_years,
        &quotes,
    )
    .map_err(to_wasm_err)?;
    let exp_ns = UnixNanos((time_to_expiry_years * 365.25 * 86_400.0 * 1e9) as u64);
    let vols: Vec<f64> = eval_strikes
        .iter()
        .map(|&k| {
            svi.implied_vol(sym, PriceTicks(k as i64), exp_ns, OptionRight::Call)
                .unwrap_or(0.0)
        })
        .collect();
    Ok(Float64Array::from(vols.as_slice()))
}

/// Computes institutional portfolio tail-risk metrics (`Sortino`, `Calmar`, `Omega`, `VaR`, `CVaR`, `Cornish-Fisher VaR`).
///
/// # Errors
///
/// Throws `ValidationError` if returns slice is too short or non-finite.
#[wasm_bindgen(js_name = portfolioRiskMetricsJson)]
pub fn portfolio_risk_metrics_json(
    returns: &[f64],
    periods_per_year: f64,
    risk_free_per_period: f64,
) -> Result<String, JsValue> {
    let metrics =
        PortfolioRiskMetrics::from_returns(returns, periods_per_year, risk_free_per_period)
            .map_err(to_wasm_err)?;
    serialize_wasm_json(&metrics)
}

/// Renders an 80-column desk blotter and self-contained HTML5 tearsheet from a JSON summary.
///
/// # Errors
///
/// Throws a JavaScript `ValidationError` if `summary_json` is malformed.
#[wasm_bindgen(js_name = renderTearsheet)]
pub fn render_tearsheet(summary_json: &str) -> Result<WasmReport, JsValue> {
    let (blotter_text, html_body) =
        render_tearsheet_from_json(summary_json, ReportTheme::Auto).map_err(to_wasm_err)?;
    Ok(WasmReport {
        title_str: String::from("Stratyx Tearsheet"),
        subtitle_str: String::new(),
        blotter_text,
        html_body,
        json_body: summary_json.to_owned(),
    })
}

/// Returns all 16 canonical multi-asset strategy template descriptors as JSON.
///
/// # Errors
///
/// Throws if JSON serialization fails.
#[wasm_bindgen(js_name = listStrategyTemplatesJson)]
pub fn list_strategy_templates_json() -> Result<String, JsValue> {
    let tpls = canonical_strategy_templates();
    serialize_wasm_json(&tpls)
}

/// Simulates a `Uniswap v3` concentrated-liquidity LP range with CEX perpetual delta-hedging and pathwise `LVR`.
///
/// # Errors
///
/// Throws `ValidationError` if prices, fee tier, liquidity, or swaps are invalid.
#[wasm_bindgen(js_name = simulateConcentratedAmmJson)]
pub fn simulate_concentrated_amm_json(
    initial_spot: f64,
    fee_whole_bps: i32,
    price_lower: f64,
    price_upper: f64,
    liquidity: f64,
    hedge_band_token0: f64,
    signed_swaps: &[f64],
) -> Result<String, JsValue> {
    let sim = core_simulate_concentrated_amm(
        initial_spot,
        fee_whole_bps,
        price_lower,
        price_upper,
        liquidity,
        hedge_band_token0,
        signed_swaps,
    )
    .map_err(to_wasm_err)?;
    serialize_wasm_json(&sim)
}

struct WasmMftStrategy<'a> {
    on_bar: &'a JsFunction,
    price_scale: f64,
    known_symbols: Vec<SymbolId>,
    callback_err: Option<JsValue>,
}

impl EngineStrategy for WasmMftStrategy<'_> {
    fn on_bar<C: StrategyContext>(&mut self, ctx: &mut C, bar: &stratyx::data::Bar) {
        if self.callback_err.is_some() {
            return;
        }
        let ps = self.price_scale.max(1e-9);
        let pos_obj = Object::new();
        for &s in &self.known_symbols {
            set_prop(
                &pos_obj,
                &s.to_string(),
                &JsValue::from_f64(ctx.position_lots(s).0 as f64),
            );
        }
        let bar_obj = Object::new();
        set_prop(
            &bar_obj,
            "symbol",
            &JsValue::from_str(&bar.symbol.to_string()),
        );
        set_prop(&bar_obj, "openNs", &JsValue::from_f64(bar.open_ns.0 as f64));
        set_prop(
            &bar_obj,
            "closeNs",
            &JsValue::from_f64(bar.close_ns.0 as f64),
        );
        set_prop(
            &bar_obj,
            "open",
            &JsValue::from_f64((bar.open.0 as f64) / ps),
        );
        set_prop(
            &bar_obj,
            "high",
            &JsValue::from_f64((bar.high.0 as f64) / ps),
        );
        set_prop(&bar_obj, "low", &JsValue::from_f64((bar.low.0 as f64) / ps));
        set_prop(
            &bar_obj,
            "close",
            &JsValue::from_f64((bar.close.0 as f64) / ps),
        );
        set_prop(&bar_obj, "volume", &JsValue::from_f64(bar.volume.0 as f64));

        let state = Object::new();
        set_prop(&state, "nowNs", &JsValue::from_f64(ctx.now_ns().0 as f64));
        set_prop(
            &state,
            "cashBalance",
            &JsValue::from_f64(ctx.cash_balance()),
        );
        set_prop(&state, "positions", &pos_obj);

        let res = self.on_bar.call2(&JsValue::NULL, &state, &bar_obj);
        let cmds_val = match res {
            Ok(v) => v,
            Err(e) => {
                self.callback_err = Some(e);
                return;
            }
        };
        if !Array::is_array(&cmds_val) {
            return;
        }
        for item in Array::from(&cmds_val).iter() {
            let Some(kind) = get_str_prop(&item, "kind") else {
                continue;
            };
            match kind.as_str() {
                "market" => {
                    let Some(sym_s) = get_str_prop(&item, "symbol") else {
                        continue;
                    };
                    let Ok(sym) = SymbolId::new(&sym_s) else {
                        continue;
                    };
                    let side = if get_str_prop(&item, "side").as_deref() == Some("Sell") {
                        Side::Sell
                    } else {
                        Side::Buy
                    };
                    let qty = get_f64_prop(&item, "qty").unwrap_or(0.0) as i64;
                    if qty > 0 {
                        ctx.submit_command(OrderCommand::Submit {
                            venue: VenueId(1),
                            symbol: sym,
                            side,
                            order_type: OrderType::Market,
                            qty: LotQty(qty),
                            tif: TimeInForce::Ioc,
                            flags: OrderFlags::default(),
                        });
                    }
                }
                "limit" => {
                    let Some(sym_s) = get_str_prop(&item, "symbol") else {
                        continue;
                    };
                    let Ok(sym) = SymbolId::new(&sym_s) else {
                        continue;
                    };
                    let side = if get_str_prop(&item, "side").as_deref() == Some("Sell") {
                        Side::Sell
                    } else {
                        Side::Buy
                    };
                    let px = get_f64_prop(&item, "price").unwrap_or(0.0);
                    let qty = get_f64_prop(&item, "qty").unwrap_or(0.0) as i64;
                    if qty > 0 && px.is_finite() && px > 0.0 {
                        let ticks = ((px * self.price_scale).round() as i64).max(1);
                        ctx.submit_command(OrderCommand::Submit {
                            venue: VenueId(1),
                            symbol: sym,
                            side,
                            order_type: OrderType::Limit {
                                limit_price: PriceTicks(ticks),
                            },
                            qty: LotQty(qty),
                            tif: TimeInForce::Gtc,
                            flags: OrderFlags::default(),
                        });
                    }
                }
                "bracket" => {
                    let Some(sym_s) = get_str_prop(&item, "symbol") else {
                        continue;
                    };
                    let Ok(sym) = SymbolId::new(&sym_s) else {
                        continue;
                    };
                    let side = if get_str_prop(&item, "side").as_deref() == Some("Sell") {
                        Side::Sell
                    } else {
                        Side::Buy
                    };
                    let tp = get_f64_prop(&item, "takeProfit").unwrap_or(0.0);
                    let sl = get_f64_prop(&item, "stopLoss").unwrap_or(0.0);
                    let qty = get_f64_prop(&item, "qty").unwrap_or(0.0) as i64;
                    if qty > 0 && tp > 0.0 && sl > 0.0 {
                        ctx.submit_command(OrderCommand::SubmitBracket {
                            venue: VenueId(1),
                            symbol: sym,
                            entry_side: side,
                            entry_limit_price: None,
                            take_profit_price: PriceTicks(
                                ((tp * self.price_scale).round() as i64).max(1),
                            ),
                            stop_loss_price: PriceTicks(
                                ((sl * self.price_scale).round() as i64).max(1),
                            ),
                            qty: LotQty(qty),
                        });
                    }
                }
                "cancelAll" => {
                    let sym = get_str_prop(&item, "symbol").and_then(|s| SymbolId::new(&s).ok());
                    ctx.submit_command(OrderCommand::CancelAll { symbol: sym });
                }
                _ => {}
            }
        }
    }
}

/// Runs an intraday multi-asset `MFT` event-driven strategy (`onBar` + `submitBracket`) in WebAssembly.
///
/// # Errors
///
/// Throws `ValidationError` or propagates JavaScript callback exceptions.
#[wasm_bindgen(js_name = runMftBarsBacktestJson)]
pub fn run_mft_bars_backtest_json(
    bars_csv: &str,
    on_bar: &JsFunction,
    initial_cash: f64,
    price_scale: f64,
) -> Result<String, JsValue> {
    let bars = stratyx::data::parse_bars_csv(bars_csv, price_scale).map_err(to_wasm_err)?;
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
    let sim = MultiAssetEventSimulator::new(cfg, 2).map_err(to_wasm_err)?;
    let mut strat = WasmMftStrategy {
        on_bar,
        price_scale,
        known_symbols: syms,
        callback_err: None,
    };
    let out = sim.run(&mut strat, &bars, &[], &[]).map_err(to_wasm_err)?;
    if let Some(err) = strat.callback_err {
        return Err(err);
    }
    serialize_wasm_json(&out)
}
