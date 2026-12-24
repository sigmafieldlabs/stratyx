---
description: Run cross-asset time-series momentum, carry and Johansen VECM relative-value backtests under linear spread and square-root market impact costs.
learn: microstructure/4.2
numbers: [2002]
---

# Backtest cross-asset momentum, stat-arb and carry

`Universe.backtest` evaluates multi-asset target weights causally: weights $\mathbf{w}_t$ formed at bar close $t$ earn period return $t \to t + 1$ after charging both linear half-spread/commission basis points and non-linear square-root market impact on turnover $\Delta w_{i,t}$:

$$
r_{p,t+1}^{\text{net}} = \sum_{i=1}^{N} w_{i,t} r_{i,t+1} - \sum_{i=1}^{N} |\Delta w_{i,t}| c_{\text{lin}} - \sum_{i=1}^{N} Y \, \sigma_i \sqrt{\frac{|\Delta w_{i,t}| E_t}{\text{ADV}_i}}
$$

Every `BacktestOutcome` (`BacktestRun` in JavaScript and Rust) carries a 45-metric institutional scorecard—including Lo (2002) autocorrelation-adjusted Smart Sharpe, Probabilistic Sharpe Ratio (`PSR`), Conditional Drawdown-at-Risk (`CDaR95`), and market-impact capacity—plus zero-copy equity and return buffers and `.show()`.

## Allocate across macro CTA futures with trend and carry

Systematic macro and Commodity Trading Advisor (`CTA`) desks blend **Time-Series Momentum (`TSMOM`)** over trailing `lookback_bars` with cross-asset **carry**, scaling gross exposure inversely with realized covariance to maintain a constant `target_annual_vol`:

$$
s_{i,t} = (1 - \theta_{\text{carry}}) \, \mathrm{sign}(r_{i,t-L:t}) + \theta_{\text{carry}} \, c_{i,t}, \qquad \mathbf{w}_t \propto \frac{\sigma_{\text{target}}}{\hat{\sigma}_{p,t}} \mathbf{s}_t
$$

`datasets.multi_asset_macro_futures_universe()` spans five liquid futures contracts across asset classes: S&P 500 equity index (`ES`), 10-Year US Treasury note (`ZN`), Euro FX (`E6`), COMEX Gold (`GC`), and WTI Crude Oil (`CL`).

[macro-cta-futures.py](../../examples/backtest-multi-asset-strategies/macro-cta-futures.py)

Over 782 daily sessions (`2024-01-02` to `2026-12-31`) with a 20-bar trend window, `0.30` carry blend weight, and `12%` annualized volatility target (`0.12`), `Strategy.trend_carry` compounds starting capital to \$1,093,568.98 (+9.4% net, +2.92% `CAGR`) after \$3,760 in futures execution friction. Multi-asset diversification across negatively correlated bonds (`ZN`), commodities (`GC`, `CL`), FX (`E6`), and equities (`ES`) compresses maximum drawdown to 0.22% (`CDaR95` 0.17%) for a 5.61 annualized Sharpe (4.33 Smart Sharpe, 100.0% `PSR`) and 0.02 beta against the passive `1/N` buy-and-hold baseline.

## Backtest a rolling fixed-income relative-value basket

Unlike directional macro trends, fixed-income arbitrage harvests mean-reverting spread dislocations between swap curves and corporate credit indices. `datasets.rates_credit_rv_universe()` aligns five daily fixed-income instruments (`UST2Y`, `UST10Y`, `SOFR10Y`, `CDXIG`, `IGCORP`) under 1.0 bps one-way institutional dealer costs.

[rates-credit-rv-basket.py](../../examples/backtest-multi-asset-strategies/rates-credit-rv-basket.py)

`Strategy.johansen_basket` re-estimates the 5-asset `VECM` inside a 45-bar causal window at each step, opening `1.2` gross-leverage basket positions whenever the spread breaches `1.8` standard deviations and exiting at `0.35`. Across 543 daily periods, the blotter separates gross basis convergence from \$18,835.47 in turnover costs (88 bps/yr drag, ending equity \$982.3K and -1.77% maximum drawdown), demonstrating why relative-value desks widen entry thresholds (`entry_z >= 2.2`) or execute passively to protect thin fixed-income basis alpha from bid-ask friction.

> [!TIP]
> Pass `benchmark="equal_weight"` (`{ benchmark: "equal_weight" }` in JavaScript, `.benchmark("equal_weight")` in Rust) on universes without an external equity index, or `benchmark="SPY"` on `datasets.multi_asset_universe()` to compute Information Ratio, Jensen's $\alpha$, and realized $\beta$ against a named market series.
