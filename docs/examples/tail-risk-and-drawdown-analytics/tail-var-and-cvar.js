import { Strategy, datasets, portfolioRiskMetrics } from "stratyx";

const universe = datasets.multiAssetUniverse();
const strategy = Strategy.kalmanPairs({
  entryZ: 1.75,
  exitZ: 0.35,
  stopZ: 4.0,
  grossLeverage: 1.0,
});
const bt = universe.backtest(strategy, { benchmark: "SPY" });
bt.show();

const m = portfolioRiskMetrics(bt.netReturnsArray(), 252.0, 0.0);
console.log(
  `CAGR=${(m.annualized_return * 100).toFixed(2)}% ` +
    `Vol=${(m.annualized_volatility * 100).toFixed(2)}% ` +
    `MaxDD=${m.max_drawdown_pct.toFixed(2)}%`,
);
console.log(
  `Sharpe=${m.sharpe_ratio.toFixed(2)} ` +
    `Sortino=${m.sortino_ratio.toFixed(2)} ` +
    `Calmar=${m.calmar_ratio.toFixed(2)} ` +
    `Omega=${m.omega_ratio.toFixed(2)} ` +
    `ProfitFactor=${m.profit_factor.toFixed(2)}`,
);
console.log(
  `WinRate=${(m.win_rate * 100).toFixed(1)}% ` +
    `Skew=${m.skewness.toFixed(3)} ` +
    `ExKurt=${m.excess_kurtosis.toFixed(3)} ` +
    `TailRatio=${m.tail_ratio.toFixed(2)}`,
);
console.log(
  `Hist95: VaR=${(m.historical_var_95 * 100).toFixed(2)}% ` +
    `CVaR=${(m.historical_cvar_95 * 100).toFixed(2)}%`,
);
console.log(
  `Tail99: VaR=${(m.historical_var_99 * 100).toFixed(2)}% ` +
    `CVaR=${(m.historical_cvar_99 * 100).toFixed(2)}% ` +
    `CF-VaR=${(m.cornish_fisher_var_99 * 100).toFixed(2)}%`,
);
bt.free();
universe.free();
