import { Strategy, datasets, portfolioRiskMetrics } from "stratyx";

const universe = datasets.multiAssetUniverse();
const candidates = [
  [
    "Kalman Pairs",
    Strategy.kalmanPairs({
      entryZ: 1.75,
      exitZ: 0.35,
      stopZ: 4.0,
      grossLeverage: 1.0,
    }),
  ],
  [
    "TSMOM + Carry",
    Strategy.trendCarry({
      lookbackBars: 5,
      carryWeight: 0.25,
      targetAnnualVol: 0.12,
    }),
  ],
  [
    "PIT EPS Factor",
    Strategy.pitFactor("eps", {
      quantileFraction: 0.25,
      grossLeverage: 1.0,
    }),
  ],
];

const pad = (val, width) => val.padStart(width, " ");
for (const [label, spec] of candidates) {
  const bt = universe.backtest(spec);
  const m = portfolioRiskMetrics(bt.netReturnsArray(), 252.0, 0.0);
  console.log(
    `${label.padEnd(14, " ")} ` +
      `Sortino=${pad(m.sortino_ratio.toFixed(2), 5)} ` +
      `Calmar=${pad(m.calmar_ratio.toFixed(2), 5)} ` +
      `Omega=${pad(m.omega_ratio.toFixed(2), 4)} ` +
      `CVaR99=${pad((m.historical_cvar_99 * 100).toFixed(2), 4)}% ` +
      `CF99=${pad((m.cornish_fisher_var_99 * 100).toFixed(2), 4)}% ` +
      `DD=${pad(m.max_drawdown_pct.toFixed(2), 5)}%`,
  );
  bt.free();
}
universe.free();
