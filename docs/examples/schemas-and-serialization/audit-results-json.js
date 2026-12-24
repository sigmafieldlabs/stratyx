import { Strategy, Tca, datasets } from "stratyx";

const universe = datasets.multiAssetUniverse();
const bt = universe.backtest(
  Strategy.kalmanPairs({
    entryZ: 1.75,
    exitZ: 0.35,
    stopZ: 4.0,
    grossLeverage: 1.0,
  }),
  { benchmark: "SPY" },
);

const auditPayload = JSON.parse(bt.resultsJson());
const rm = auditPayload.risk_metrics;
console.log(
  `Audit Backtest JSON: strategy='${auditPayload.strategy_name}' ` +
    `points=${auditPayload.equity_curve.length} ` +
    `final=$${auditPayload.final_equity.toFixed(2)}`,
);
console.log(
  `  Sharpe=${auditPayload.annualized_sharpe.toFixed(2)} ` +
    `PSR=${(auditPayload.probabilistic_sharpe_prob * 100).toFixed(1)}% ` +
    `CF_VaR99=${(rm.cornish_fisher_var_99 * 100).toFixed(2)}%`,
);
bt.free();
universe.free();

const tcaReq = {
  side: "Buy",
  target_qty: 10000.0,
  executed_qty: 9500.0,
  decision_price: 185.0,
  arrival_price: 185.04,
  avg_fill_price: 185.12,
  horizon_close_price: 185.3,
  explicit_fees_cash: 19.0,
};
const tcaRes = Tca.evaluate(JSON.stringify(tcaReq));
console.log(
  `Audit TCA JSON: delay=$${tcaRes.delay_cost_cash.toFixed(2)} ` +
    `impact=$${tcaRes.execution_impact_cash.toFixed(2)} ` +
    `opp=$${tcaRes.opportunity_cost_cash.toFixed(2)} ` +
    `total=${tcaRes.total_shortfall_bps.toFixed(2)} bps`,
);
