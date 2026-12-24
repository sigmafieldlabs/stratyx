import { Strategy, datasets, setShowHandler } from "stratyx";

const feed = datasets.l3EquityFeed();
const maker = Strategy.avellanedaStoikov({
  riskAversionGamma: 0.05,
  intensityKappa: 1.2,
  volatilityTicks: 2.0,
  horizonSec: 30.0,
  quoteLots: 25,
  maxInventoryLots: 250,
  hysteresisTicks: 1,
});
const run = feed.replay(maker);

const blotterLines = run.toText().trimEnd().split("\n");
const maxCols = Math.max(...blotterLines.map((line) => [...line].length));
console.log(`Blotter lines=${blotterLines.length} max_width=${maxCols}`);
for (const line of blotterLines.slice(0, 4)) {
  console.log(line);
}

const captured = [];
setShowHandler((html) => captured.push(html));
run.show();
setShowHandler(null);

const html = captured[0];
const svgCount = html.split("<svg").length - 1;
const hasThemes = html.includes("lg-light") && html.includes("lg-dark");
console.log(
  `Captured HTML: count=${captured.length} ` +
    `doctype=${html.startsWith("<!DOCTYPE html>")} ` +
    `svgs=${svgCount} dual_logos=${hasThemes}`,
);
run.free();
feed.free();
