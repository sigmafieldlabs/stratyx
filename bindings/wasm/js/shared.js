// Shared JavaScript facade over wasm-bindgen bindings (`U7`).
// Zero financial mathematics lives here: all orderbook replay, execution optimization,
// cointegration, Hawkes MLE, option pricing, risk analytics, and TCA execute in Rust.
import * as raw from './stratyx.js';

let customShowHandler = null;
let defaultHostShow = null;

export function configureDefaultShow(fn) {
  defaultHostShow = fn;
}

export function setShowHandler(handler) {
  customShowHandler = handler ?? null;
}

function dispatchShow(html, target) {
  if (typeof customShowHandler === 'function') {
    customShowHandler(html, target);
    return true;
  }
  if (typeof defaultHostShow === 'function') {
    return defaultHostShow(html, target);
  }
  return false;
}

function toJsonString(value) {
  return typeof value === 'string' ? value : JSON.stringify(value);
}

function toFloat64Weights(weights) {
  if (weights instanceof Float64Array) {
    return weights;
  }
  if (Array.isArray(weights)) {
    if (weights.length > 0 && (Array.isArray(weights[0]) || ArrayBuffer.isView(weights[0]))) {
      const flat = [];
      for (const row of weights) {
        for (const v of row) flat.push(Number(v));
      }
      return Float64Array.from(flat);
    }
    return Float64Array.from(weights, Number);
  }
  if (ArrayBuffer.isView(weights)) {
    return Float64Array.from(weights, Number);
  }
  throw new TypeError('weights must be a Float64Array, 1D number[], or 2D number[][]');
}

function makeValidationError(path, message) {
  const err = new Error(`${path}: ${message}`);
  err.name = 'ValidationError';
  err.issues = [{ path, message }];
  return err;
}

let patched = false;

export function installFacade() {
  if (patched) return;
  patched = true;

  const {
    Report,
    ReplayRun,
    ExecutionComparison,
    BasketExecutionRun,
    Feed,
    BacktestRun,
    StrategyComparison,
    WalkForwardRun,
    Universe,
    TcaRun,
  } = raw;

  const disposableClasses = [
    Report,
    ReplayRun,
    ExecutionComparison,
    BasketExecutionRun,
    Feed,
    BacktestRun,
    StrategyComparison,
    WalkForwardRun,
    Universe,
    TcaRun,
  ];

  for (const Cls of disposableClasses) {
    if (typeof Symbol.dispose === 'symbol' && Cls?.prototype && !Cls.prototype[Symbol.dispose]) {
      Cls.prototype[Symbol.dispose] = function dispose() {
        this.free();
      };
    }
  }

  const showableClasses = [
    Report,
    ReplayRun,
    ExecutionComparison,
    BasketExecutionRun,
    BacktestRun,
    StrategyComparison,
    WalkForwardRun,
    TcaRun,
  ];

  for (const Cls of showableClasses) {
    if (!Cls?.prototype) continue;
    Cls.prototype.toString = function toString() {
      return this.toText();
    };
    Cls.prototype.show = function show(target) {
      return dispatchShow(this.toHtml(), target);
    };
  }

  const rawFromL3Csv = Feed.fromL3Csv.bind(Feed);
  Feed.fromL3Csv = function fromL3Csv(csvText, priceScale = 100.0) {
    return rawFromL3Csv(csvText, priceScale);
  };

  const rawFeedFromBarsCsv = Feed.fromBarsCsv.bind(Feed);
  Feed.fromBarsCsv = function fromBarsCsv(csvText, priceScale = 100.0) {
    return rawFeedFromBarsCsv(csvText, priceScale);
  };

  const rawResampleJson = Feed.prototype.resampleJson;
  Feed.prototype.resample = function resample(barSpec) {
    return JSON.parse(rawResampleJson.call(this, toJsonString(barSpec)));
  };

  const rawReplay = Feed.prototype.replay;
  Feed.prototype.replay = function replay(strategy, risk = undefined) {
    const riskStr = risk !== undefined && risk !== null ? toJsonString(risk) : undefined;
    return rawReplay.call(this, toJsonString(strategy), riskStr);
  };

  const rawReplayCustom = Feed.prototype.replayCustom;
  Feed.prototype.replayCustom = function replayCustom(name, handler, risk = undefined) {
    const isObj =
      handler !== null && typeof handler === 'object' && typeof handler.onBookTop === 'function';
    const bboFn = isObj ? handler.onBookTop.bind(handler) : handler;
    if (typeof bboFn !== 'function') {
      throw new TypeError(
        'replayCustom expects a (ctx, bbo) callback or an object with onBookTop(ctx, bbo)',
      );
    }
    const fillFn =
      isObj && typeof handler.onFill === 'function' ? handler.onFill.bind(handler) : undefined;

    const bridgeBbo = (bbo, inventoryLots, nowNs) => {
      const cmds = [];
      const ctx = {
        inventoryLots,
        nowNs,
        buyLimit(price, qty, opts = {}) {
          cmds.push({
            kind: 'limit',
            side: 'Buy',
            price: Number(price),
            qty: Math.trunc(qty),
            postOnly: Boolean(opts.postOnly ?? opts.post_only ?? false),
            postOnlySlide: Boolean(opts.postOnlySlide ?? opts.post_only_slide ?? false),
            ioc: Boolean(opts.ioc ?? false),
          });
        },
        sellLimit(price, qty, opts = {}) {
          cmds.push({
            kind: 'limit',
            side: 'Sell',
            price: Number(price),
            qty: Math.trunc(qty),
            postOnly: Boolean(opts.postOnly ?? opts.post_only ?? false),
            postOnlySlide: Boolean(opts.postOnlySlide ?? opts.post_only_slide ?? false),
            ioc: Boolean(opts.ioc ?? false),
          });
        },
        buyMarket(qty) {
          cmds.push({ kind: 'market', side: 'Buy', qty: Math.trunc(qty) });
        },
        sellMarket(qty) {
          cmds.push({ kind: 'market', side: 'Sell', qty: Math.trunc(qty) });
        },
        cancel(clientOrderId) {
          cmds.push({ kind: 'cancel', clientOrderId: Math.trunc(clientOrderId) });
        },
        cancelAll() {
          cmds.push({ kind: 'cancelAll' });
        },
      };
      bboFn(ctx, bbo);
      return cmds;
    };

    const riskStr = risk !== undefined && risk !== null ? toJsonString(risk) : undefined;
    return rawReplayCustom.call(this, name, bridgeBbo, fillFn, riskStr);
  };

  const rawCompareExec = Feed.prototype.compareExecution;
  Feed.prototype.compareExecution = function compareExecution(mandate, methods) {
    return rawCompareExec.call(this, toJsonString(mandate), toJsonString(methods));
  };

  const rawUniverseFromBars = Universe.fromBarsCsv.bind(Universe);
  Universe.fromBarsCsv = function fromBarsCsv(barsCsv, priceScale = 100.0, fundamentalsCsv = undefined) {
    return rawUniverseFromBars(barsCsv, priceScale, fundamentalsCsv ?? undefined);
  };

  Universe.prototype.symbols = function symbols() {
    return JSON.parse(this.symbolsJson());
  };

  Universe.prototype.benchmarkNames = function benchmarkNames() {
    return JSON.parse(this.benchmarkNamesJson());
  };

  const parseBacktestOpts = (opts) => {
    if (typeof opts === 'number') {
      return { initialEquity: opts, periodsPerYear: 252.0, benchmarkJson: undefined };
    }
    const initialEquity = opts?.initialEquity ?? opts?.initial_equity ?? 1_000_000.0;
    const periodsPerYear = opts?.periodsPerYear ?? opts?.periods_per_year ?? 252.0;
    let benchmarkJson;
    const bmRets = opts?.benchmarkReturns ?? opts?.benchmark_returns;
    const bmName = opts?.benchmark;
    if (bmRets && typeof bmRets === 'object') {
      benchmarkJson = JSON.stringify({
        CustomReturns: {
          name: String(bmRets.name ?? 'Benchmark'),
          returns: Array.from(bmRets.returns ?? []),
        },
      });
    } else if (typeof bmName === 'string' && bmName.trim().length > 0) {
      const t = bmName.trim();
      if (t.toLowerCase() === 'equal_weight' || t === '1/N') {
        benchmarkJson = JSON.stringify('EqualWeightBuyAndHold');
      } else {
        benchmarkJson = JSON.stringify({ Named: t });
      }
    }
    return { initialEquity, periodsPerYear, benchmarkJson };
  };

  const rawBacktest = Universe.prototype.backtest;
  Universe.prototype.backtest = function backtest(strategy, opts = 1_000_000.0) {
    const { initialEquity, periodsPerYear, benchmarkJson } = parseBacktestOpts(opts);
    return rawBacktest.call(
      this,
      toJsonString(strategy),
      initialEquity,
      periodsPerYear,
      benchmarkJson,
    );
  };

  const rawBacktestWeights = Universe.prototype.backtestWeights;
  Universe.prototype.backtestWeights = function backtestWeights(name, weights, opts = {}) {
    const { initialEquity, periodsPerYear, benchmarkJson } = parseBacktestOpts(opts);
    const buf = toFloat64Weights(weights);
    return rawBacktestWeights.call(
      this,
      name,
      buf,
      initialEquity,
      periodsPerYear,
      benchmarkJson,
    );
  };

  Universe.prototype.customStrategy = function customStrategy(name, stepFn) {
    if (typeof name !== 'string' || name.trim().length === 0) {
      throw makeValidationError('custom_weights.name', 'custom strategy name cannot be empty');
    }
    if (typeof stepFn !== 'function') {
      throw new TypeError('customStrategy expects a (ctx) => weights callback');
    }
    const syms = Object.freeze(this.symbols());
    const nAssets = syms.length;
    const T = this.nPeriods();
    const closes = this.closePricesArray();
    const returns = this.periodReturnsArray();
    const timestamps = this.closeTimestampsArray();
    const allWeights = new Float64Array(T * nAssets);

    for (let t = 0; t < T; t += 1) {
      const ts = timestamps[t];
      const ctx = {
        periodIndex: t,
        nAssets,
        symbols: syms,
        timestampNs: ts,
        closePrices: closes.subarray(t * nAssets, (t + 1) * nAssets),
        priceHistory: closes.subarray(0, (t + 1) * nAssets),
        returnHistory: returns.subarray(0, t * nAssets),
        fundamental: (symbol, metric) => this.fundamentalAsOf(symbol, metric, ts),
      };
      const stepW = toFloat64Weights(stepFn(ctx));
      if (stepW.length !== nAssets) {
        throw makeValidationError(
          'custom_strategy.step_weights',
          `step ${t} returned ${stepW.length} weights, expected ${nAssets} (one per symbol)`,
        );
      }
      for (let a = 0; a < nAssets; a += 1) {
        if (!Number.isFinite(stepW[a])) {
          throw makeValidationError(
            'custom_weights.weights',
            `non-finite weight at step ${t}, asset ${a}`,
          );
        }
      }
      allWeights.set(stepW, t * nAssets);
    }

    return Strategy.customWeights(name, allWeights);
  };

  Universe.prototype.backtestCustom = function backtestCustom(name, stepFn, opts = {}) {
    const spec = this.customStrategy(name, stepFn);
    return this.backtestWeights(name, spec.weights, opts);
  };

  const rawCompare = Universe.prototype.compare;
  Universe.prototype.compare = function compare(candidates) {
    return rawCompare.call(this, toJsonString(candidates));
  };

  const rawWalkForward = Universe.prototype.walkForward;
  Universe.prototype.walkForward = function walkForward(mode, candidates) {
    return rawWalkForward.call(this, toJsonString(mode), toJsonString(candidates));
  };
}

export const datasets = {
  file: (name) => raw.datasetFile(name),
  l3EquityFeed: () => raw.Feed.datasetL3Equity(),
  multiAssetUniverse: () => raw.Universe.datasetMultiAsset(),
  executionMandate: () => JSON.parse(raw.datasetExecutionMandateJson()),
  sampleFillsTca: () => raw.datasetSampleTca(),
};

export const Strategy = {
  avellanedaStoikov: (opts = {}) => ({
    type: 'avellaneda_stoikov',
    risk_aversion_gamma: opts.riskAversionGamma ?? opts.risk_aversion_gamma ?? 0.05,
    intensity_kappa: opts.intensityKappa ?? opts.intensity_kappa ?? 1.2,
    volatility_ticks: opts.volatilityTicks ?? opts.volatility_ticks ?? 2.0,
    horizon_sec: opts.horizonSec ?? opts.horizon_sec ?? 30.0,
    quote_lots: opts.quoteLots ?? opts.quote_lots ?? 25,
    max_inventory_lots: opts.maxInventoryLots ?? opts.max_inventory_lots ?? 250,
    hysteresis_ticks: opts.hysteresisTicks ?? opts.hysteresis_ticks ?? 1,
  }),
  glft: (opts = {}) => ({
    type: 'glft_market_maker',
    gamma: opts.gamma ?? 0.05,
    sigma_ticks: opts.sigmaTicks ?? opts.sigma_ticks ?? 2.0,
    intensity_a: opts.intensityA ?? opts.intensity_a ?? 1.5,
    kappa: opts.kappa ?? 1.2,
    quote_lots: opts.quoteLots ?? opts.quote_lots ?? 25,
    max_inventory_lots: opts.maxInventoryLots ?? opts.max_inventory_lots ?? 200,
  }),
  optionsMarketMaker: (opts = {}) => ({
    type: 'options_market_maker',
    atm_vol: opts.atmVol ?? opts.atm_vol ?? 0.24,
    svi_rho: opts.sviRho ?? opts.svi_rho ?? -0.35,
    half_spread_ticks: opts.halfSpreadTicks ?? opts.half_spread_ticks ?? 2.0,
    vega_skew_coeff: opts.vegaSkewCoeff ?? opts.vega_skew_coeff ?? 0.02,
    mmp_max_fills: opts.mmpMaxFills ?? opts.mmp_max_fills ?? 5,
  }),
  defiAmmLp: (opts = {}) => ({
    type: 'defi_amm_lp',
    price_lower: opts.priceLower ?? opts.price_lower ?? 175.0,
    price_upper: opts.priceUpper ?? opts.price_upper ?? 195.0,
    liquidity: opts.liquidity ?? 100_000.0,
    hedge_band_token0: opts.hedgeBandToken0 ?? opts.hedge_band_token0 ?? 2.5,
  }),
  kalmanPairs: (opts = {}) => ({
    type: 'kalman_pairs',
    entry_z: opts.entryZ ?? opts.entry_z ?? 1.75,
    exit_z: opts.exitZ ?? opts.exit_z ?? 0.35,
    stop_z: opts.stopZ ?? opts.stop_z ?? 4.0,
    gross_leverage: opts.grossLeverage ?? opts.gross_leverage ?? 1.0,
  }),
  johansenBasket: (opts = {}) => ({
    type: 'johansen_basket',
    lookback_bars: opts.lookbackBars ?? opts.lookback_bars ?? 16,
    entry_z: opts.entryZ ?? opts.entry_z ?? 1.5,
    exit_z: opts.exitZ ?? opts.exit_z ?? 0.3,
    gross_leverage: opts.grossLeverage ?? opts.gross_leverage ?? 1.0,
  }),
  trendCarry: (opts = {}) => ({
    type: 'trend_carry',
    lookback_bars: opts.lookbackBars ?? opts.lookback_bars ?? 5,
    carry_weight: opts.carryWeight ?? opts.carry_weight ?? 0.25,
    target_annual_vol: opts.targetAnnualVol ?? opts.target_annual_vol ?? 0.12,
  }),
  pitFactor: (metric = 'eps', opts = {}) => ({
    type: 'cross_sectional_factor',
    metric,
    quantile_fraction: opts.quantileFraction ?? opts.quantile_fraction ?? 0.25,
    gross_leverage: opts.grossLeverage ?? opts.gross_leverage ?? 1.0,
  }),
  modularPipeline: (opts = {}) => ({
    type: 'modular_pipeline',
    momentum_lookback: opts.momentumLookback ?? opts.momentum_lookback ?? 3,
    pipeline: opts.pipeline ?? {
      universe_filter: {
        min_price: 5.0,
        min_adv_notional: 5_000_000.0,
        max_spread_bps: 35.0,
        max_constituents: 100,
      },
      construction: {
        type: 'dollar_neutral_ir_weighted',
        gross_leverage: 1.5,
        max_weight: 0.4,
        turnover_buffer: 0.01,
      },
      execution: {
        type: 'twap_slices',
        slices: opts.slices ?? 2,
      },
      risk_overlay: {
        drawdown_brake_start: 0.08,
        drawdown_hard_stop: 0.16,
        max_gross_leverage: 2.0,
        max_single_weight: 0.25,
      },
    },
  }),
  customWeights: (name, weights) => ({
    type: 'custom_weights',
    name,
    weights: Array.from(toFloat64Weights(weights)),
  }),
};

export const ExecMethod = {
  twap: () => ({ type: 'twap' }),
  vwap: (uShapeCurvature = 1.2) => ({ type: 'vwap', u_shape_curvature: uShapeCurvature }),
  pov: (targetRate = 0.1) => ({ type: 'pov', target_rate: targetRate }),
  almgrenChriss: (riskAversionLambda = 1e-4, alphaDrift = 0.0) => ({
    type: 'almgren_chriss',
    risk_aversion_lambda: riskAversionLambda,
    alpha_drift: alphaDrift,
  }),
  obizhaevaWang: (resilienceRho = 0.15) => ({
    type: 'obizhaeva_wang',
    resilience_rho: resilienceRho,
  }),
};

export const RiskPolicy = {
  institutionalDefault: (overrides = {}) => ({
    max_order_lots: overrides.maxOrderLots ?? overrides.max_order_lots ?? 5_000,
    max_position_lots: overrides.maxPositionLots ?? overrides.max_position_lots ?? 25_000,
    price_collar_whole_bps:
      overrides.priceCollarWholeBps ?? overrides.price_collar_whole_bps ?? 150,
    max_drawdown_cash: overrides.maxDrawdownCash ?? overrides.max_drawdown_cash ?? 100_000.0,
    max_otr: overrides.maxOtr ?? overrides.max_otr ?? 20.0,
    otr_grace_orders: overrides.otrGraceOrders ?? overrides.otr_grace_orders ?? 25,
    duplicate_window_ns:
      overrides.duplicateWindowNs ?? overrides.duplicate_window_ns ?? 10_000_000,
    max_identical_orders: overrides.maxIdenticalOrders ?? overrides.max_identical_orders ?? 4,
  }),
  create: (overrides = {}) => RiskPolicy.institutionalDefault(overrides),
};

export const OrderMandate = {
  create: (symbol, side, totalQty, opts = {}) => ({
    symbol,
    side,
    total_qty: totalQty,
    horizon_minutes: opts.horizonMinutes ?? opts.horizon_minutes ?? 30.0,
    slices: opts.slices ?? 10,
    arrival_price: opts.arrivalPrice ?? opts.arrival_price ?? 100.0,
    volatility_per_min: opts.volatilityPerMin ?? opts.volatility_per_min ?? 0.12,
    temp_impact_eta: opts.tempImpactEta ?? opts.temp_impact_eta ?? 2.5e-5,
    perm_impact_gamma: opts.permImpactGamma ?? opts.perm_impact_gamma ?? 5.0e-6,
  }),
  buy: (symbol, totalQty, opts = {}) => OrderMandate.create(symbol, 'Buy', totalQty, opts),
  sell: (symbol, totalQty, opts = {}) => OrderMandate.create(symbol, 'Sell', totalQty, opts),
  solveBasket: (symbols, spec) =>
    raw.solveBasketExecution(toJsonString(symbols), toJsonString(spec)),
};

export const Tca = {
  fromFillsCsv: (csvText) => raw.evaluateFillsTcaCsv(csvText),
  evaluate: (request) => JSON.parse(raw.evaluateTcaJson(toJsonString(request))),
};

export function solveBasketExecution(symbols, spec) {
  return raw.solveBasketExecution(toJsonString(symbols), toJsonString(spec));
}

export function fitJohansen(nPeriods, nAssets, series, arDiffLags = 1) {
  const buf = series instanceof Float64Array ? series : Float64Array.from(series);
  return JSON.parse(raw.fitJohansenJson(nPeriods, nAssets, buf, arDiffLags));
}

export function fitHawkes(timestampsSec) {
  const buf =
    timestampsSec instanceof Float64Array ? timestampsSec : Float64Array.from(timestampsSec);
  return JSON.parse(raw.fitHawkesJson(buf));
}

export function calibrateSviSmile(forwardTicks, timeToExpiryYears, strikeVolQuotes, evalStrikes) {
  const strikesBuf =
    evalStrikes instanceof Float64Array ? evalStrikes : Float64Array.from(evalStrikes);
  return raw.calibrateSviSmileVols(
    forwardTicks,
    timeToExpiryYears,
    toJsonString(strikeVolQuotes),
    strikesBuf,
  );
}

export function portfolioRiskMetrics(returns, periodsPerYear = 252.0, riskFreePerPeriod = 0.0) {
  const buf = returns instanceof Float64Array ? returns : Float64Array.from(returns);
  return JSON.parse(raw.portfolioRiskMetricsJson(buf, periodsPerYear, riskFreePerPeriod));
}
