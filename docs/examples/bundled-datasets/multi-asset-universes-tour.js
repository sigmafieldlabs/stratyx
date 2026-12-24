import { datasets } from "stratyx";

const universes = [
  ["Equities + PIT", datasets.multiAssetUniverse()],
  ["Macro Futures", datasets.multiAssetMacroFuturesUniverse()],
  ["Rates & Credit", datasets.ratesCreditRvUniverse()],
];
for (const [label, univ] of universes) {
  const syms = univ.symbols().join(", ");
  const bms = univ.benchmarkNames().join(", ") || "none";
  console.log(
    `${label}: ${syms} | ${univ.nPeriods()} periods | benchmarks: ${bms}`,
  );
}
