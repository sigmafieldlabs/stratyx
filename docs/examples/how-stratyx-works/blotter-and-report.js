import { datasets } from "stratyx";

const tca = datasets.sampleFillsTca();
const venues = JSON.parse(tca.venueScorecardsJson());
const bps = tca.totalShortfallBps().toFixed(2);
const cash = tca.totalShortfallCash().toFixed(2);

console.log(`Shortfall: ${bps} bps ($${cash}) across ${venues.length} venues`);
console.log(tca.toText().trimEnd());
tca.show();
