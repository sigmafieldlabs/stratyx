import {
  ExecMethod,
  OrderMandate,
  RiskPolicy,
  Strategy,
  datasets,
} from "stratyx";

const strategyJson = JSON.stringify(
  Strategy.avellanedaStoikov({
    riskAversionGamma: 0.05,
    intensityKappa: 1.2,
    volatilityTicks: 2.0,
    horizonSec: 30.0,
    quoteLots: 25,
    maxInventoryLots: 200,
    hysteresisTicks: 1,
  }),
);
const riskJson = JSON.stringify(
  RiskPolicy.create({
    maxOrderLots: 50,
    maxPositionLots: 200,
    priceCollarWholeBps: 150,
    maxDrawdownCash: 50000.0,
    maxOtr: 20.0,
  }),
);

const feed = datasets.l3EquityFeed();
const replay = feed.replay(strategyJson, riskJson);
const inv = replay.finalInventoryLots();
const invStr = inv >= 0 ? `+${inv}` : `${inv}`;
const pnl = replay.netPnlCash();
const pnlStr = pnl >= 0 ? `+${pnl.toFixed(2)}` : pnl.toFixed(2);
console.log(
  `Persisted AS JSON: fills=${replay.fillCount()} ` +
    `end_inv=${invStr} pnl=$${pnlStr}`,
);
replay.free();

const mandateJson = JSON.stringify(
  OrderMandate.buy("AAPL", 25000.0, {
    horizonMinutes: 30.0,
    slices: 6,
    arrivalPrice: 185.0,
  }),
);
const methodsJson = JSON.stringify([
  ExecMethod.twap(),
  ExecMethod.almgrenChriss(0.0001, 0.0),
]);
const execOut = feed.compareExecution(mandateJson, methodsJson);
for (const tr of JSON.parse(execOut.trajectoriesJson())) {
  console.log(
    `  ${tr.label.padEnd(24, " ")} ` +
      `IS=${tr.expected_shortfall_bps.toFixed(2)} bps ` +
      `risk=${tr.timing_risk_std_bps.toFixed(2)} bps`,
  );
}
execOut.free();
feed.free();

const badJson =
  '{"type":"kalman_pairs","entry_z":0.5,"exit_z":1.2,' +
  '"stop_z":0.4,"gross_leverage":-1.0}';
const univ = datasets.multiAssetUniverse();
try {
  univ.backtest(badJson);
} catch (err) {
  const paths = err.issues.map((i) => i.path).join(", ");
  console.log(`Rejected invalid JSON (${err.issues.length} issues): ${paths}`);
} finally {
  univ.free();
}
