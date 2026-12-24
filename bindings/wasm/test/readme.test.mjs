import assert from 'node:assert/strict';
import test from 'node:test';

import {
  ExecMethod,
  Execution,
  ExecutionModel,
  MlModelSpec,
  OrderMandate,
  Resolution,
  RiskPolicy,
  Runner,
  Strategy,
  Tca,
  datasets,
  setShowHandler,
  simulateConcentratedAmm,
  strategyTemplates,
} from '../pkg/node.js';

test('Node synchronous auto-init facade, [Symbol.dispose], 80-col blotters, and README workflows execute end-to-end', () => {
  const capturedHtml = [];
  setShowHandler((html) => {
    capturedHtml.push(html);
  });

  try {
    // 1. Queue-aware L3 Market-Making Replay
    const feed = datasets.l3EquityFeed();
    assert.equal(feed.symbol(), 'AAPL');
    assert.ok(feed.eventCount() >= 10);

    const bars = feed.resample({ Volume: { lots_per_bar: 250 } });
    assert.ok(Array.isArray(bars) && bars.length >= 1);

    const replay = feed.replay(
      Strategy.avellanedaStoikov({ quoteLots: 20, riskAversionGamma: 0.05 }),
      RiskPolicy.create({ maxOrderLots: 250, maxPositionLots: 1_000 }),
    );
    assert.ok(replay.fillCount() >= 0);
    assert.ok(replay.midPriceArray() instanceof Float64Array);
    for (const line of `${replay}`.split('\n')) {
      assert.ok(line.length <= 80, `exceeded 80 columns: ${line}`);
    }
    assert.equal(replay.show(), true);

    // 2. Single-Asset Execution Frontier + Coupled Cross-Impact Matrix Basket
    const mandate = OrderMandate.buy('AAPL', 50_000, {
      horizonMinutes: 30,
      slices: 10,
      arrivalPrice: 185.0,
    });
    const execCmp = feed.compareExecution(mandate, [
      ExecMethod.twap(),
      ExecMethod.vwap(1.2),
      ExecMethod.almgrenChriss(1e-4),
      ExecMethod.obizhaevaWang(0.15),
    ]);
    assert.equal(execCmp.trajectoryCount(), 4);
    assert.ok(execCmp.trajectoryInventoryArray(0) instanceof Float64Array);
    execCmp.show();

    const basket = OrderMandate.solveBasket(['AAPL', 'QQQ'], {
      initial_quantities: [25_000.0, 0.0],
      horizon_sec: 1800.0,
      steps: 10,
      risk_aversion: 2.5e-4,
      temp_impact_matrix: [4e-5, 0.0, 0.0, 8e-6],
      covariance_matrix: [0.04, 0.032, 0.032, 0.03],
      perm_impact_matrix: null,
    });
    assert.equal(basket.nAssets(), 2);
    assert.equal(basket.inventoryMatrixArray().length, 22);
    basket.show();

    // 3. Multi-Asset Research Universe, Tournament (DSR & CSCV/PBO), and Rolling Walk-Forward
    const universe = datasets.multiAssetUniverse();
    assert.equal(universe.symbols().length, 5);
    assert.deepEqual(universe.benchmarkNames(), ['SPY']);

    const bt = universe.backtest(Strategy.modularPipeline({ momentumLookback: 15 }), {
      benchmark: 'SPY',
    });
    assert.ok(bt.equityCurveArray() instanceof Float64Array);
    assert.match(bt.toHtml(), /Underwater Drawdown/);
    assert.match(bt.toHtml(), /Monthly Net Returns Matrix/);
    bt.show();

    const candidates = [
      ['Kalman Pairs', Strategy.kalmanPairs()],
      ['Johansen VECM', Strategy.johansenBasket({ lookbackBars: 14 })],
      ['TSMOM + Carry', Strategy.trendCarry({ lookbackBars: 4 })],
      ['PIT EPS Factor', Strategy.pitFactor('eps')],
    ];
    const tournament = universe.compare(candidates);
    assert.ok(tournament.pbo() >= 0.0 && tournament.pbo() <= 1.0);
    tournament.show();

    const wf = universe.walkForward(
      { RollingWalkForward: { train_periods: 16, test_periods: 6 } },
      candidates,
    );
    assert.ok(wf.oosEquityCurveArray() instanceof Float64Array);
    assert.ok(JSON.parse(wf.foldsJson()).length >= 1);
    wf.show();

    // 4. Post-Trade Perold 4-Part Implementation Shortfall & MiFID II Venue Scorecards
    const tca = Tca.fromFillsCsv(datasets.file('multi_venue_fills.csv'));
    assert.ok(Number.isFinite(tca.totalShortfallBps()));
    assert.ok(JSON.parse(tca.venueScorecardsJson()).length >= 2);
    tca.show();

    assert.equal(capturedHtml.length, 7);
    for (const doc of capturedHtml) {
      assert.match(doc, /<svg /);
    }

    if (typeof Symbol.dispose === 'symbol') {
      tca[Symbol.dispose]();
      wf[Symbol.dispose]();
      tournament[Symbol.dispose]();
      bt[Symbol.dispose]();
      universe[Symbol.dispose]();
      basket[Symbol.dispose]();
      execCmp[Symbol.dispose]();
      replay[Symbol.dispose]();
      feed[Symbol.dispose]();
    } else {
      tca.free();
      wf.free();
      tournament.free();
      bt.free();
      universe.free();
      basket.free();
      execCmp.free();
      replay.free();
      feed.free();
    }
    } finally {
      setShowHandler(null);
    }
  },
);

test('Custom event-driven L3 strategies and causal Float64Array multi-asset backtests execute end-to-end', () => {
  const feed = datasets.l3EquityFeed();
  const universe = datasets.multiAssetUniverse();
  try {
    // 1. Arrow-function event-driven L3 custom strategy
    const customL3 = feed.replayCustom('JS Imbalance Maker', (ctx, bbo) => {
      ctx.cancelAll();
      if (bbo.imbalance >= -0.5 && ctx.inventoryLots < 100) {
        ctx.buyLimit(bbo.bid, 15, { postOnly: true, postOnlySlide: true });
      }
      if (bbo.imbalance <= 0.5 && ctx.inventoryLots > -100) {
        ctx.sellLimit(bbo.ask, 15, { postOnly: true, postOnlySlide: true });
      }
    });
    assert.match(customL3.toText(), /JS Imbalance Maker/);
    customL3.free();

    // 2. Stateful object handler with onBookTop + onFill
    const sniper = {
      fills: 0,
      onBookTop(ctx, bbo) {
        if (this.fills === 0 && bbo.askQty > 0) {
          ctx.buyMarket(5);
        }
      },
      onFill(orderId, side, price, qty) {
        assert.ok(orderId >= 1);
        assert.ok(side === 'Buy' || side === 'Sell');
        assert.ok(price > 0 && qty > 0);
        this.fills += 1;
      },
    };
    const sniperRun = feed.replayCustom('JS Stateful Sniper', sniper);
    assert.ok(sniper.fills >= 1);
    assert.equal(sniperRun.fillCount(), sniper.fills);
    sniperRun.free();

    // 3. Exceptions thrown in JS callbacks surface directly
    assert.throws(
      () =>
        feed.replayCustom('Broken JS', () => {
          throw new Error('custom js callback boom');
        }),
      /custom js callback boom/,
    );

    // 4. Direct Float64Array weights & zero-lookahead causal BarStepContext
    const nAssets = universe.symbols().length;
    const T = universe.nPeriods();
    const weights = new Float64Array(T * nAssets).fill(1.0 / nAssets);
    const btW = universe.backtestWeights('JS Equal Weight', weights);
    assert.ok(btW.finalEquity() > 0);
    btW.free();

    assert.throws(
      () => universe.backtestWeights('BadShape', [0.5, 0.5]),
      (err) => err.name === 'ValidationError' && Array.isArray(err.issues),
    );

    const customSpec = universe.customStrategy('JS Causal PIT L/S', (ctx) => {
      assert.equal(ctx.closePrices.length, nAssets);
      assert.equal(ctx.priceHistory.length, (ctx.periodIndex + 1) * nAssets);
      assert.equal(ctx.returnHistory.length, ctx.periodIndex * nAssets);
      const scores = ctx.symbols.map(
        (sym, i) => (ctx.fundamental(sym, 'eps') ?? 0.0) / Math.max(ctx.closePrices[i], 1.0),
      );
      const mean = scores.reduce((a, b) => a + b, 0) / nAssets;
      const centered = scores.map((s) => s - mean);
      const gross = Math.max(
        centered.reduce((a, b) => a + Math.abs(b), 0),
        1e-9,
      );
      return centered.map((s) => s / gross);
    });

    const btCustom = universe.backtestCustom('JS Causal PIT L/S', (ctx) => {
      const scores = ctx.symbols.map(
        (sym, i) => (ctx.fundamental(sym, 'eps') ?? 0.0) / Math.max(ctx.closePrices[i], 1.0),
      );
      const mean = scores.reduce((a, b) => a + b, 0) / nAssets;
      const centered = scores.map((s) => s - mean);
      const gross = Math.max(
        centered.reduce((a, b) => a + Math.abs(b), 0),
        1e-9,
      );
      return centered.map((s) => s / gross);
    });
    assert.match(btCustom.toText(), /JS Causal PIT L\/S/);
    btCustom.free();

    const tourney = universe.compare([
      ['JS Causal PIT L/S', customSpec],
      ['Kalman Pairs', Strategy.kalmanPairs()],
    ]);
    assert.equal(JSON.parse(tourney.candidatesJson()).length, 2);
    tourney.free();
  } finally {
    universe.free();
    feed.free();
  }
});

test('Cross-asset datasets, AMM LVR, strategyTemplates, and Runner.backtest parity work in WASM', () => {
  const perp = datasets.l3CryptoPerpFeed();
  const fx = datasets.l3FxSpotFeed();
  const macro = datasets.multiAssetMacroFuturesUniverse();
  const rv = datasets.ratesCreditRvUniverse();
  try {
    assert.equal(perp.symbol(), 'BTCUSDT');
    assert.equal(fx.symbol(), 'EURUSD');
    assert.ok(macro.symbols().includes('ES'));
    assert.ok(rv.symbols().includes('SOFR10Y'));
  } finally {
    perp.free();
    fx.free();
    macro.free();
    rv.free();
  }

  assert.equal(strategyTemplates().length, 16);
  const amm = simulateConcentratedAmm({
    initialSpot: 3500.0,
    feeWholeBps: 5,
    priceLower: 3200.0,
    priceUpper: 3800.0,
    liquidity: 250_000.0,
    hedgeBandToken0: 0.5,
    signedSwaps: [12.0, -35_000.0, 18.0],
  });
  assert.ok(amm.lp_fees_earned_quote > 0);

  class ScreenedMlScript {
    initialize(ctx) {
      ctx.setStartDate(2024, 1, 1);
      ctx.setEndDate(2025, 12, 31);
      ctx.setCash(500_000.0);
      ctx.setExecutionModel(ExecutionModel.crossMargin(5.0).feesBps(-0.5, 2.0).setLatencyUs(40));
      this.btc = ctx.addCrypto('BTCUSDT', Resolution.Daily, 'generic_feed');
      this.fast = ctx.ema(this.btc, 8);
      this.slow = ctx.ema(this.btc, 21);
      this.ml = ctx.addMlModel(
        this.btc,
        MlModelSpec.walkForwardRidgeGbdt(['ofi_zscore', 'vpin_50', 'frac_diff_close']),
      );
    }

    onData(ctx, data) {
      if (!this.slow.isReady) return;
      const boost = this.ml.isReady && this.ml.predictBps(data) > 0 ? 0.15 : 0.0;
      if (this.fast.value > this.slow.value) {
        ctx.setHoldings(this.btc, 0.35 + boost, Execution.AlmgrenChriss);
      } else {
        ctx.liquidate(this.btc);
      }
    }
  }

  const run = Runner.backtest(new ScreenedMlScript());
  try {
    assert.ok(run.finalEquity() > 0);
    assert.match(run.toText(), /ScreenedMlScript/);
    assert.match(run.toHtml(), /<svg/);
  } finally {
    run.free();
  }
});
