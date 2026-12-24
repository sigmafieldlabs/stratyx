import { datasets } from "stratyx";

const feed = datasets.l3EquityFeed();
const clocks = [
  ["Tick(12)", { Tick: { trades_per_bar: 12 } }],
  ["Volume(2200)", { Volume: { lots_per_bar: 2200 } }],
  ["Dollar(35M)", { Dollar: { tick_lots_per_bar: 35000000 } }],
];

for (const [label, spec] of clocks) {
  const bars = feed.resample(spec);
  const firstPx = (bars[0].close / 100.0).toFixed(2);
  const lastPx = (bars[bars.length - 1].close / 100.0).toFixed(2);
  const vol0 = bars[0].volume;
  console.log(
    `${label}: ${bars.length} bars` +
      ` | first $${firstPx} (${vol0} lots)` +
      ` | last $${lastPx}`,
  );
}
