import { Tca } from "stratyx";

const blotterCsv = [
  "fill_ns,venue,symbol,side,qty,fill_price," +
    "mid_at_fill,mid_plus_1s,fee_cash",
  "1792071001000000000,IEX_DARK,AAPL,Buy,1200," +
    "185.000,185.005,185.022,1.20",
  "1792071002000000000,EDGX_INV,AAPL,Buy,1000," +
    "185.010,185.010,184.960,-2.80",
  "1792071003000000000,NASDAQ,AAPL,Buy,1400," +
    "185.020,185.012,185.026,4.20",
  "1792071004000000000,BATS_LIT,AAPL,Buy,1400," +
    "185.040,185.020,184.965,5.60",
].join("\n");

const tca = Tca.fromFillsCsv(blotterCsv);
console.log(tca.text());
tca.show();

for (const v of JSON.parse(tca.venueScorecardsJson())) {
  const tag = v.adverse_selection_1s_bps < -1.0 ? "TOXIC" : "CLEAN";
  const sp = v.spread_capture_bps.toFixed(2).padStart(5);
  const net = v.net_markout_1s_bps.toFixed(2).padStart(5);
  console.log(
    `${v.venue.padEnd(8)} | ${tag} | spread=${sp} | net_1s=${net} bps`,
  );
}
