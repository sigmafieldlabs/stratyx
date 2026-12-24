import { datasets } from "stratyx";

const feed = datasets.l3EquityFeed();
const spec = {
  type: "ml_microstructure",
  entry_threshold: 0.45,
  ofi_weight: 0.65,
  imbalance_weight: 0.35,
  order_lots: 20,
};

const run = feed.replay(spec);
console.log(run.text());
run.show();
const mkr = (run.makerFillRatio() * 100.0).toFixed(1);
const pnl = run.netPnlCash().toFixed(2);
console.log(
  `fills=${run.fillCount()} | maker_ratio=${mkr}% | net_pnl=$${pnl}`,
);
