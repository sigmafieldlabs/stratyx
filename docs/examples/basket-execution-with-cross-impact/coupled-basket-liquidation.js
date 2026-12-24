import { OrderMandate } from "stratyx";

const hMat = [
  0.03, 0.008, 0.01,
  0.008, 0.026, 0.009,
  0.01, 0.009, 0.042,
];
const covMat = [
  0.022, 0.015, 0.019,
  0.015, 0.018, 0.016,
  0.019, 0.016, 0.036,
];

const run = OrderMandate.solveBasket(["AAPL", "MSFT", "NVDA"], {
  initial_quantities: [12_000.0, 8_000.0, 15_000.0],
  horizon_sec: 900.0,
  steps: 6,
  risk_aversion: 1e-4,
  temp_impact_matrix: hMat,
  covariance_matrix: covMat,
  perm_impact_matrix: null,
});
console.log(run.text());
run.show();

const riskStd = Math.sqrt(run.executionVariance());
const imp = run.expectedImpactCost().toFixed(2);
console.log(`impact=$${imp} | risk_std=$${riskStd.toFixed(2)}`);
