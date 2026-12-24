import { Tca, datasets } from "stratyx";

const csvText = datasets.file("multi_venue_fills.csv");
const tca = Tca.fromFillsCsv(csvText);
console.log(tca.text());
tca.show();

for (const v of JSON.parse(tca.venueScorecardsJson())) {
  const sh = (v.volume_share * 100.0).toFixed(1).padStart(4);
  const adv = v.adverse_selection_1s_bps.toFixed(2).padStart(5);
  const net = v.net_markout_1s_bps.toFixed(2).padStart(5);
  console.log(
    `${v.venue.padEnd(8)} | share=${sh}% | adv_1s=${adv} | net_1s=${net} bps`,
  );
}
