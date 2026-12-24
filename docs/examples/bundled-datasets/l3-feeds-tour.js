import { datasets } from "stratyx";

const feeds = [
  ["Equity MBO", datasets.l3EquityFeed()],
  ["Crypto Perp", datasets.l3CryptoPerpFeed()],
  ["FX Spot ECN", datasets.l3FxSpotFeed()],
];
for (const [label, feed] of feeds) {
  console.log(`${label}: ${feed.symbol()} | ${feed.eventCount()} events`);
}

for (const name of [
  "aapl_l3.csv",
  "multi_venue_fills.csv",
  "pit_fundamentals.csv",
]) {
  const rows = datasets.file(name).trim().split("\n").length - 1;
  console.log(`Fixture ${name}: ${rows} rows`);
}
