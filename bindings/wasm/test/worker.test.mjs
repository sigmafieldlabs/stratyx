import assert from 'node:assert/strict';
import test from 'node:test';

import { StratyxWorkerClient, ValidationError } from '../pkg/client.js';
import { Strategy, datasets } from '../pkg/node.js';

test('StratyxWorkerClient executes off-thread workflows with zero-copy Float64Array transfers and rehydrates ValidationError', async () => {
  const client = await StratyxWorkerClient.create();
  try {
    assert.equal(await client.version(), '0.1.0');

    const replay = await client.replayL3({
      strategy: Strategy.avellanedaStoikov({ quoteLots: 15 }),
    });
    assert.ok(replay.fillCount >= 0);
    assert.ok(replay.midPrices instanceof Float64Array && replay.midPrices.length >= 1);
    assert.ok(replay.inventories instanceof Float64Array);
    assert.match(replay.reportHtml, /<!DOCTYPE html>/);

    const basket = await client.solveBasketExecution({
      symbols: ['AAPL', 'QQQ'],
      spec: {
        initial_quantities: [15_000.0, 0.0],
        horizon_sec: 900.0,
        steps: 6,
        risk_aversion: 2.0e-4,
        temp_impact_matrix: [4e-5, 0.0, 0.0, 8e-6],
        covariance_matrix: [0.04, 0.032, 0.032, 0.03],
        perm_impact_matrix: null,
      },
    });
    assert.equal(basket.nAssets, 2);
    assert.ok(basket.inventoryMatrix instanceof Float64Array && basket.inventoryMatrix.length === 14);

    const wf = await client.walkForward({
      mode: { RollingWalkForward: { train_periods: 16, test_periods: 6 } },
      candidates: [
        ['Kalman', Strategy.kalmanPairs()],
        ['Trend', Strategy.trendCarry({ lookbackBars: 4 })],
      ],
    });
    assert.ok(wf.oosEquityCurve instanceof Float64Array && wf.oosEquityCurve.length > 1);
    assert.ok(wf.folds.length >= 1);

    const tca = await client.evaluateTca();
    assert.ok(Number.isFinite(tca.totalShortfallBps));
    assert.ok(Array.isArray(tca.venueScorecards));

    const cmpExec = await client.compareExecution({
      methods: [{ type: 'twap' }, { type: 'almgren_chriss', risk_aversion_lambda: 1e-4, alpha_drift: 0 }],
    });
    assert.equal(cmpExec.trajectories.length, 2);

    const tourney = await client.backtestTournament({
      candidates: [
        ['Kalman', Strategy.kalmanPairs()],
        ['Modular', Strategy.modularPipeline()],
      ],
    });
    assert.ok(tourney.pbo >= 0.0 && tourney.pbo <= 1.0);

    const refUniv = datasets.multiAssetUniverse();
    const nAssets = refUniv.symbols().length;
    const nPeriods = refUniv.nPeriods();
    const customWeights = new Float64Array(nPeriods * nAssets).fill(1.0 / nAssets);
    const btWorker = await client.backtestWeights({
      name: 'Worker Equal Weight',
      weights: customWeights,
      transferWeights: true,
    });
    assert.ok(btWorker.finalEquity > 0);
    assert.ok(btWorker.equityCurve instanceof Float64Array && btWorker.equityCurve.length >= 2);

    const ac = await client.almgrenChriss({
      initialQty: 20_000,
      horizonSec: 600,
      steps: 8,
      volatility: 0.02,
      tempImpactEta: 2e-5,
      riskAversion: 1e-4,
    });
    assert.ok(ac.schedule instanceof Float64Array && ac.schedule.length === 9);

    await assert.rejects(
      () =>
        client.replayL3({
          l3Csv:
            'ts_ns,action,symbol,order_id,side,price,qty\nbad,add,AAPL,1,Buy,185.0,100\n2000,NOPE,AAPL,2,Buy,185.0,100\n',
          strategy: Strategy.avellanedaStoikov(),
        }),
      (err) => {
        assert.ok(err instanceof ValidationError);
        assert.ok(Array.isArray(err.issues) && err.issues.length >= 2);
        return true;
      },
    );
  } finally {
    await client.terminate();
  }
});
