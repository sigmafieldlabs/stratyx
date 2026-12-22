// Stratyx Web Worker & Node `worker_threads` execution host (`U7`).
// Runs L3 queue replays, multi-asset backtest tournaments, walk-forward validation,
// basket Almgren-Chriss execution, and TCA audits off the main thread with zero-copy
// `Float64Array` buffer transfers.

import init, {
  Feed,
  Universe,
  almgrenChrissSchedule,
  datasetExecutionMandateJson,
  datasetSampleTca,
  evaluateFillsTcaCsv,
  solveBasketExecution,
  version,
} from './stratyx.js';

function toJsonString(value) {
  return typeof value === 'string' ? value : JSON.stringify(value);
}

function dispatch(method, params = {}) {
  switch (method) {
    case 'version':
      return { value: version(), transfer: [] };

    case 'replayL3': {
      const feed = params.l3Csv
        ? Feed.fromL3Csv(params.l3Csv, params.priceScale ?? 100.0)
        : Feed.datasetL3Equity();
      try {
        const run = feed.replay(
          toJsonString(params.strategy),
          params.risk ? toJsonString(params.risk) : undefined,
        );
        try {
          const midPrices = run.midPriceArray();
          const inventories = run.inventoryArray();
          const value = {
            netPnlCash: run.netPnlCash(),
            fillCount: run.fillCount(),
            makerFillRatio: run.makerFillRatio(),
            finalInventoryLots: run.finalInventoryLots(),
            cancelRejectRaces: run.cancelRejectRaces(),
            midPrices,
            inventories,
            reportText: run.toText(),
            reportHtml: run.toHtml(),
          };
          return { value, transfer: [midPrices.buffer, inventories.buffer] };
        } finally {
          run.free();
        }
      } finally {
        feed.free();
      }
    }

    case 'compareExecution': {
      const feed = params.l3Csv
        ? Feed.fromL3Csv(params.l3Csv, params.priceScale ?? 100.0)
        : Feed.datasetL3Equity();
      try {
        const mandateJson = params.mandate
          ? toJsonString(params.mandate)
          : datasetExecutionMandateJson();
        const cmp = feed.compareExecution(mandateJson, toJsonString(params.methods));
        try {
          return {
            value: {
              trajectories: JSON.parse(cmp.trajectoriesJson()),
              reportText: cmp.toText(),
              reportHtml: cmp.toHtml(),
            },
            transfer: [],
          };
        } finally {
          cmp.free();
        }
      } finally {
        feed.free();
      }
    }

    case 'solveBasketExecution': {
      const run = solveBasketExecution(toJsonString(params.symbols), toJsonString(params.spec));
      try {
        const inventoryMatrix = run.inventoryMatrixArray();
        const tradeListMatrix = run.tradeListMatrixArray();
        return {
          value: {
            nAssets: run.nAssets(),
            steps: run.steps(),
            expectedImpactCost: run.expectedImpactCost(),
            executionVariance: run.executionVariance(),
            inventoryMatrix,
            tradeListMatrix,
            reportText: run.toText(),
            reportHtml: run.toHtml(),
          },
          transfer: [inventoryMatrix.buffer, tradeListMatrix.buffer],
        };
      } finally {
        run.free();
      }
    }

    case 'backtestWeights': {
      const universe = params.barsCsv
        ? Universe.fromBarsCsv(
            params.barsCsv,
            params.priceScale ?? 100.0,
            params.fundamentalsCsv ?? undefined,
          )
        : Universe.datasetMultiAsset();
      try {
        const buf =
          params.weights instanceof Float64Array
            ? params.weights
            : Float64Array.from(params.weights);
        const run = universe.backtestWeights(
          params.name,
          buf,
          params.initialEquity ?? 1_000_000.0,
          params.periodsPerYear ?? 252.0,
        );
        try {
          const equityCurve = run.equityCurveArray();
          const netReturns = run.netReturnsArray();
          return {
            value: {
              annualizedSharpe: run.annualizedSharpe(),
              probabilisticSharpeProb: run.probabilisticSharpeProb(),
              maxDrawdownPct: run.maxDrawdownPct(),
              finalEquity: run.finalEquity(),
              totalCostCash: run.totalCostCash(),
              equityCurve,
              netReturns,
              reportText: run.toText(),
              reportHtml: run.toHtml(),
            },
            transfer: [equityCurve.buffer, netReturns.buffer],
          };
        } finally {
          run.free();
        }
      } finally {
        universe.free();
      }
    }

    case 'backtestTournament': {
      const universe = params.barsCsv
        ? Universe.fromBarsCsv(
            params.barsCsv,
            params.priceScale ?? 100.0,
            params.fundamentalsCsv ?? undefined,
          )
        : Universe.datasetMultiAsset();
      try {
        const cmp = universe.compare(toJsonString(params.candidates));
        try {
          return {
            value: {
              pbo: cmp.pbo(),
              candidates: JSON.parse(cmp.candidatesJson()),
              reportText: cmp.toText(),
              reportHtml: cmp.toHtml(),
            },
            transfer: [],
          };
        } finally {
          cmp.free();
        }
      } finally {
        universe.free();
      }
    }

    case 'walkForward': {
      const universe = params.barsCsv
        ? Universe.fromBarsCsv(
            params.barsCsv,
            params.priceScale ?? 100.0,
            params.fundamentalsCsv ?? undefined,
          )
        : Universe.datasetMultiAsset();
      try {
        const wf = universe.walkForward(toJsonString(params.mode), toJsonString(params.candidates));
        try {
          const oosEquityCurve = wf.oosEquityCurveArray();
          return {
            value: {
              oosSharpe: wf.oosSharpe(),
              meanIsSharpe: wf.meanIsSharpe(),
              sharpeRetentionRatio: wf.sharpeRetentionRatio(),
              oosEquityCurve,
              folds: JSON.parse(wf.foldsJson()),
              reportText: wf.toText(),
              reportHtml: wf.toHtml(),
            },
            transfer: [oosEquityCurve.buffer],
          };
        } finally {
          wf.free();
        }
      } finally {
        universe.free();
      }
    }

    case 'evaluateTca': {
      const run = params.fillsCsv ? evaluateFillsTcaCsv(params.fillsCsv) : datasetSampleTca();
      try {
        return {
          value: {
            totalShortfallBps: run.totalShortfallBps(),
            totalShortfallCash: run.totalShortfallCash(),
            venueScorecards: JSON.parse(run.venueScorecardsJson()),
            reportText: run.toText(),
            reportHtml: run.toHtml(),
          },
          transfer: [],
        };
      } finally {
        run.free();
      }
    }

    case 'almgrenChriss': {
      const schedule = almgrenChrissSchedule(
        params.initialQty,
        params.horizonSec,
        params.steps,
        params.volatility,
        params.tempImpactEta,
        params.riskAversion,
      );
      return { value: { schedule }, transfer: [schedule.buffer] };
    }

    default:
      throw new Error(`unknown Stratyx worker method: ${String(method)}`);
  }
}

function handleRequest(msg, replyFn) {
  const id = msg?.id;
  const method = msg?.method ?? msg?.action;
  const params = msg?.params ?? msg?.payload ?? {};
  try {
    const { value, transfer } = dispatch(method, params);
    replyFn({ id, ok: true, result: value }, transfer);
  } catch (err) {
    const issues = Array.isArray(err?.issues)
      ? err.issues.map((i) => ({ path: String(i.path), message: String(i.message) }))
      : undefined;
    replyFn(
      {
        id,
        ok: false,
        error: {
          name: err?.name ?? 'Error',
          message: err?.message ?? String(err),
          issues,
        },
      },
      [],
    );
  }
}

const isNode = typeof process !== 'undefined' && Boolean(process.versions?.node);

if (isNode) {
  const [{ parentPort }, { readFile }] = await Promise.all([
    import('node:worker_threads'),
    import('node:fs/promises'),
  ]);
  if (parentPort) {
    const wasmBytes = await readFile(new URL('./stratyx_bg.wasm', import.meta.url));
    await init({ module_or_path: wasmBytes });
    parentPort.on('message', (msg) => {
      handleRequest(msg, (payload, transfer) => parentPort.postMessage(payload, transfer));
    });
  }
} else if (typeof self !== 'undefined') {
  const ready = init();
  self.onmessage = async (event) => {
    await ready;
    handleRequest(event.data, (payload, transfer) => self.postMessage(payload, transfer));
  };
}
