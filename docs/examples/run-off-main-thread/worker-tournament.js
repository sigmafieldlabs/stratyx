import { Strategy } from "stratyx";
import { StratyxWorkerClient } from "stratyx/client.js";

const workerUrl = new URL("./stratyx/worker.js", import.meta.url);
const worker = await StratyxWorkerClient.create(workerUrl);

try {
  const candidates = [
    ["Kalman Pairs", Strategy.kalmanPairs({ entryZ: 1.75, exitZ: 0.35 })],
    ["TSMOM + Carry", Strategy.trendCarry({ lookbackBars: 10 })],
    ["PIT EPS Factor", Strategy.pitFactor("eps", { quantileFraction: 0.25 })],
  ];

  const [tournament, walkFwd, tca] = await Promise.all([
    worker.backtestTournament({ candidates }),
    worker.walkForward({
      mode: { RollingWalkForward: { train_periods: 500, test_periods: 250 } },
      candidates,
    }),
    worker.evaluateTca(),
  ]);

  console.log(
    `Worker Tournament: candidates=${tournament.candidates.length} ` +
      `PBO=${(tournament.pbo * 100).toFixed(1)}%`,
  );
  console.log(
    `Worker Walk-Forward: folds=${walkFwd.folds.length} ` +
      `IS_Sharpe=${walkFwd.meanIsSharpe.toFixed(2)} ` +
      `OOS_Sharpe=${walkFwd.oosSharpe.toFixed(2)} ` +
      `retention=${(walkFwd.sharpeRetentionRatio * 100).toFixed(1)}%`,
  );
  console.log(
    `Worker TCA Audit: shortfall=${tca.totalShortfallBps.toFixed(2)} bps ` +
      `($${tca.totalShortfallCash.toFixed(2)}) ` +
      `venues=${tca.venueScorecards.length}`,
  );
} finally {
  await worker.terminate();
}
