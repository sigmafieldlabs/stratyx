import { renderTearsheet } from "stratyx";

const summary = {
  title: "Rehydrated Execution & Alpha Desk (AAPL)",
  sharpe_ratio: 2.45,
  deflated_sharpe_prob: 0.964,
  max_drawdown_pct: 3.85,
  fill_count: 1420,
  tca: {
    delay_cost_cash: 45.0,
    execution_impact_cash: 112.5,
    opportunity_cost_cash: 28.0,
    explicit_fees_cash: -15.5,
    total_shortfall_cash: 170.0,
    total_shortfall_bps: 9.18,
  },
  risk_metrics: null,
  equity_curve: [100.0, 101.4, 100.8, 102.9, 104.2, 105.6],
};

const report = renderTearsheet(JSON.stringify(summary));
report.show();
console.log(report.toText().trimEnd());
const html = report.toHtml();
const svgCount = html.split("<svg").length - 1;
console.log(
  `Rehydrated HTML charts: svgs=${svgCount} ` +
    `waterfall=${html.includes("Perold Implementation Shortfall")}`,
);
report.free();
