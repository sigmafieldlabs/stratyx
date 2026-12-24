import { datasets } from "stratyx";

const feed = datasets.l3EquityFeed();
const universe = datasets.multiAssetUniverse();
const mandate = datasets.executionMandate();

const syms = universe.symbols().join(", ");
const bms = universe.benchmarkNames().join(", ");
const qty = Math.trunc(mandate.total_qty);

console.log(`L3 feed: ${feed.symbol()} | ${feed.eventCount()} events`);
console.log(
  `Universe: ${syms} | ${universe.nPeriods()} periods | benchmark ${bms}`,
);
console.log(
  `Mandate: ${mandate.symbol} | ${qty} shares | ${mandate.slices} slices`,
);
