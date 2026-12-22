import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';

import init, {
  Feed,
  almgrenChrissSchedule,
  americanOptionBaw,
  calibrateSviSmileVols,
  datasetFile,
  evaluateTcaJson,
  fitHawkesJson,
  fitJohansenJson,
  portfolioRiskMetricsJson,
  renderTearsheet,
  version,
} from '../pkg/stratyx.js';

const wasmBytes = await readFile(new URL('../pkg/stratyx_bg.wasm', import.meta.url));
await init({ module_or_path: wasmBytes });

test('core WASM version, datasets, Almgren-Chriss Float64Array, and tearsheet rendering work', () => {
  assert.equal(version(), '0.1.0');
  const l3Csv = datasetFile('aapl_l3.csv');
  assert.match(l3Csv, /ts_ns,action,symbol/);

  const sched = almgrenChrissSchedule(100_000, 1800, 10, 0.02, 2.5e-6, 1e-4);
  assert.ok(sched instanceof Float64Array && sched.length === 11);
  assert.ok(Math.abs(sched[0] - 100_000) < 1e-6);
  assert.ok(Math.abs(sched[10]) < 1e-6);

  const tcaJson = evaluateTcaJson(
    JSON.stringify({
      side: 'Buy',
      target_qty: 5_000,
      executed_qty: 4_800,
      decision_price: 100.0,
      arrival_price: 100.1,
      avg_fill_price: 100.25,
      horizon_close_price: 100.4,
      explicit_fees_cash: 25.0,
    }),
  );
  const tca = JSON.parse(tcaJson);
  assert.ok(Number.isFinite(tca.total_shortfall_bps));

  const rep = renderTearsheet(
    JSON.stringify({
      title: 'WASM Foundations Tearsheet',
      sharpe_ratio: 2.35,
      deflated_sharpe_prob: 0.97,
      max_drawdown_pct: 3.4,
      fill_count: 420,
      tca: null,
      equity_curve: [100.0, 101.2, 100.8, 103.5],
    }),
  );
  assert.match(rep.toText(), /WASM Foundations Tearsheet/);
  assert.match(rep.toHtml(), /<!DOCTYPE html>/);
  rep.free();
});

test('multi-issue ValidationError surfaces structured .issues paths in WASM', () => {
  assert.throws(
    () =>
      Feed.fromL3Csv(
        'ts_ns,action,symbol,order_id,side,price,qty\nnot_ts,add,AAPL,1,Buy,185.0,100\n2000,BAD_ACT,AAPL,2,Buy,185.0,100\n',
        100.0,
      ),
    (err) => {
      assert.equal(err.name, 'ValidationError');
      assert.ok(Array.isArray(err.issues) && err.issues.length >= 2);
      assert.ok(typeof err.issues[0].path === 'string');
      return true;
    },
  );
});

test('Tier-2 quantitative kernels (Johansen VECM, Hawkes MLE, American BAW, SVI, Tail VaR) work in WASM', () => {
  // 3-asset cointegrated series (60 periods x 3 assets)
  const nPeriods = 60;
  const series = new Float64Array(nPeriods * 3);
  let factor = 100.0;
  for (let t = 0; t < nPeriods; t++) {
    factor += ((t % 5) - 2) * 0.35;
    series[t * 3] = factor + Math.sin(t * 0.7) * 0.25;
    series[t * 3 + 1] = 0.5 * factor + 20.0 + Math.cos(t * 0.9) * 0.22;
    series[t * 3 + 2] = 150.0 + t * 0.15 + Math.sin(t * 0.3) * 0.4;
  }
  const johansen = JSON.parse(fitJohansenJson(nPeriods, 3, series, 1));
  assert.equal(johansen.trace_stats.length, 3);
  assert.equal(johansen.dominant_weights.length, 3);

  // Hawkes arrival timestamps in seconds
  const ts = new Float64Array(48);
  let cur = 0.05;
  for (let i = 0; i < ts.length; i++) {
    cur += i % 4 === 0 ? 0.03 : 0.22;
    ts[i] = cur;
  }
  const hawkes = JSON.parse(fitHawkesJson(ts));
  assert.ok(hawkes.mu > 0 && hawkes.branching_ratio >= 0 && hawkes.branching_ratio < 1.0);

  // American Put early-exercise premium >= intrinsic value (K - S = 15)
  const putPx = americanOptionBaw(false, 85.0, 100.0, 0.5, 0.25, 0.06, 0.0);
  assert.ok(putPx >= 15.0);

  // Gatheral SVI smile calibration
  const quotes = [
    [9000, 0.29],
    [9500, 0.25],
    [10000, 0.22],
    [10500, 0.225],
    [11000, 0.245],
  ];
  const vols = calibrateSviSmileVols(
    10000,
    0.25,
    JSON.stringify(quotes),
    Float64Array.from([9000, 10000, 11000]),
  );
  assert.ok(vols instanceof Float64Array && vols.length === 3);
  assert.ok(vols[0] > 0.15 && vols[1] > 0.15);

  // Institutional tail-risk metrics (Sortino, Calmar, CVaR >= VaR, Cornish-Fisher)
  const rets = Float64Array.from([
    0.012, -0.008, 0.015, 0.004, -0.019, 0.011, 0.009, -0.005, 0.014, -0.024, 0.018, 0.007,
  ]);
  const risk = JSON.parse(portfolioRiskMetricsJson(rets, 252.0, 0.0));
  assert.ok(risk.historical_cvar_95 >= risk.historical_var_95);
  assert.ok(risk.historical_cvar_99 >= risk.historical_var_99);
});
