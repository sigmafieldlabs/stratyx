import { calibrateSviSmile } from "stratyx";

const quotes = [
  [17000.0, 0.295],
  [17750.0, 0.26],
  [18500.0, 0.235],
  [19250.0, 0.224],
  [20000.0, 0.228],
];
const strikes = quotes.map(([k]) => k);
const fitted = calibrateSviSmile(18500.0, 1.0, quotes, strikes);

quotes.forEach(([kTicks, obsIv], idx) => {
  const fitIv = fitted[idx];
  const strikeUsd = (kTicks / 100.0).toFixed(2);
  const diff = (fitIv - obsIv) * 10000.0;
  const dStr = (diff >= 0 ? "+" : "") + diff.toFixed(1);
  console.log(
    `Strike $${strikeUsd}: market ${(obsIv * 100).toFixed(2)}%` +
      ` | SVI ${(fitIv * 100).toFixed(2)}% | diff ${dStr} bps`,
  );
});
