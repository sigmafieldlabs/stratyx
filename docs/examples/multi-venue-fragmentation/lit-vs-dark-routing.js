import { Tca, datasets } from "stratyx";

const fmt = (n) => (n >= 0 ? "+" : "") + n.toFixed(2);
const fillsCsv = datasets.file("multi_venue_fills.csv");
const tca = Tca.fromFillsCsv(fillsCsv);

for (const v of JSON.parse(tca.venueScorecardsJson())) {
  const share = (v.volume_share * 100).toFixed(1);
  console.log(
    `${v.venue}: share ${share}%` +
      ` | spread ${fmt(v.spread_capture_bps)} bps` +
      ` | adv1s ${fmt(v.adverse_selection_1s_bps)} bps` +
      ` | net ${fmt(v.net_markout_1s_bps)} bps`,
  );
}
console.log(tca.toText().trimEnd());
tca.show();
