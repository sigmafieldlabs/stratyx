import { Strategy, Tca, Universe } from "stratyx";

const barsCsv = `symbol,open_ns,close_ns,open,high,low,close,volume
AAPL,1000,2000,185.00,186.10,184.80,185.90,450000
MSFT,1000,2000,415.00,416.20,414.50,415.80,320000
AAPL,2000,3000,185.90,187.00,185.60,186.75,470000
MSFT,2000,3000,415.80,417.50,415.40,417.10,340000
AAPL,3000,4000,186.75,187.40,185.90,186.20,410000
MSFT,3000,4000,417.10,418.00,416.00,416.40,310000
AAPL,4000,5000,186.20,188.20,186.10,188.00,520000
MSFT,4000,5000,416.40,419.50,416.30,419.20,390000
AAPL,5000,6000,188.00,189.10,187.70,188.90,490000
MSFT,5000,6000,419.20,421.00,418.90,420.60,360000
`;

const fillsCsv = [
  "fill_ns,venue,symbol,side,qty,fill_price,mid_at_fill,mid_plus_1s,fee_cash",
  "1000,IEX_DARK,AAPL,Buy,600,185.010,185.015,185.028,0.54",
  "2000,EDGX_INV,AAPL,Buy,500,185.020,185.018,185.032,-1.40",
  "3000,NASDAQ,AAPL,Buy,900,185.032,185.024,185.030,4.95",
].join("\n");

const univ = Universe.fromBarsCsv(barsCsv, 100.0);
const bt = univ.backtest(Strategy.trendCarry({ lookbackBars: 2 }));
const tca = Tca.fromFillsCsv(fillsCsv);

const syms = univ.symbols().join(", ");
const eq = bt.finalEquity().toFixed(0);
console.log(`Universe: ${syms} | ${univ.nPeriods()} periods | Final: $${eq}`);
const venues = JSON.parse(tca.venueScorecardsJson());
console.log(
  `Custom TCA: ${tca.totalShortfallBps().toFixed(2)} bps` +
    ` ($${tca.totalShortfallCash().toFixed(2)})` +
    ` across ${venues.length} venues`,
);
