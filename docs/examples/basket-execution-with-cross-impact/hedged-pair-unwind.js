import { OrderMandate } from "stratyx";

const syms = ["AAPL", "MSFT", "NVDA"];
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

const unhedged = OrderMandate.solveBasket(syms, {
  initial_quantities: [12_000.0, 0.0, 0.0],
  horizon_sec: 900.0,
  steps: 6,
  risk_aversion: 1e-4,
  temp_impact_matrix: hMat,
  covariance_matrix: covMat,
  perm_impact_matrix: null,
});
const hedged = OrderMandate.solveBasket(syms, {
  initial_quantities: [12_000.0, -7_500.0, -4_500.0],
  horizon_sec: 900.0,
  steps: 6,
  risk_aversion: 1e-4,
  temp_impact_matrix: hMat,
  covariance_matrix: covMat,
  perm_impact_matrix: null,
});
const uStd = Math.sqrt(unhedged.executionVariance()).toFixed(2);
const hStd = Math.sqrt(hedged.executionVariance()).toFixed(2);
console.log(`unhedged_std=$${uStd} | hedged_std=$${hStd}`);
console.log(hedged.text());
hedged.show();
