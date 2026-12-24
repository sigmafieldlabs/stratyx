import { RiskPolicy, Strategy } from "stratyx";
import { StratyxWorkerClient } from "stratyx/client.js";

const worker = await StratyxWorkerClient.create();
try {
  const ver = await worker.version();
  const replay = await worker.replayL3({
    strategy: Strategy.avellanedaStoikov({
      riskAversionGamma: 0.05,
      quoteLots: 25,
      maxInventoryLots: 200,
    }),
    risk: RiskPolicy.create({ maxOrderLots: 50, maxPositionLots: 200 }),
  });
  console.log(
    `Worker v${ver} L3 Replay: fills=${replay.fillCount} ` +
      `maker=${(replay.makerFillRatio * 100).toFixed(1)}% ` +
      `pnl=$${replay.netPnlCash.toFixed(2)} ` +
      `mids_buf=${replay.midPrices.length}`,
  );

  const nPeriods = 1043;
  const nAssets = 5;
  const weights = new Float64Array(nPeriods * nAssets).fill(1.0 / nAssets);
  const bytesBefore = weights.byteLength;

  const bt = await worker.backtestWeights({
    name: "Zero-Copy Transferred 1/N",
    weights,
    transferWeights: true,
  });
  console.log(
    `Zero-copy transfer: sender_bytes=${bytesBefore}->${weights.byteLength} ` +
      `final=$${bt.finalEquity.toFixed(2)} ` +
      `sharpe=${bt.annualizedSharpe.toFixed(2)} ` +
      `curve_len=${bt.equityCurve.length}`,
  );
} finally {
  await worker.terminate();
}
