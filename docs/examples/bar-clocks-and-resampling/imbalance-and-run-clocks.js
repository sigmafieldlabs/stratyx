import { datasets } from "stratyx";

const feed = datasets.l3EquityFeed();
const clocks = [
  ["VolumeImbalance(250)", { VolumeImbalance: { abs_volume_imbalance: 250 } }],
  ["TickRun(3)", { TickRun: { run_trades_threshold: 3 } }],
];

for (const [label, spec] of clocks) {
  const bars = feed.resample(spec);
  const totTr = bars.reduce((acc, b) => acc + b.trade_count, 0);
  const meanTr = (totTr / bars.length).toFixed(1);
  const sv0 = bars[0].signed_volume;
  const lastPx = (bars[bars.length - 1].close / 100.0).toFixed(2);
  console.log(
    `${label}: ${bars.length} bars` +
      ` | mean ${meanTr} trades` +
      ` | bar0 signed ${sv0} | last $${lastPx}`,
  );
}
