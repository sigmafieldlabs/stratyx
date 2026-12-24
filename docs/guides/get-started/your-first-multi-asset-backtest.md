---
description: Backtest systematic trend-carry and point-in-time fundamental factor portfolios across five equities against an attached SPY benchmark.
learn: microstructure/5.1
---

# Backtest your first multi-asset strategy

While `Feed` simulates single-instrument order books at nanosecond resolution, `Universe` aligns
multi-asset `OHLCV` histories, market benchmarks, and SEC filing-lagged Point-in-Time (`PIT`)
fundamentals for cross-sectional and macro portfolio backtesting.

## Square-root market-impact accounting

Frictionless backtests overstate high-turnover alpha. Every `Universe.backtest` run deducts both
proportional bid-ask/fee slippage ($c_{\text{lin}}$) and institutional square-root market impact on
every rebalance trade $\Delta w_{i,t}$:

$$\text{Cost}_{i,t} = c_{\text{lin}}\,|\Delta w_{i,t}|\,E_t + Y\,\sigma_i\,|\Delta w_{i,t}|\,E_t \sqrt{\frac{|\Delta w_{i,t}|\,E_t}{\text{ADV}_i}}$$

where $E_t$ is portfolio equity (default \$1,000,000), $\sigma_i$ is daily volatility, $\text{ADV}_i$
is average daily dollar volume, and $Y$ is the square-root impact coefficient (`3.0` bps linear cost
and $Y = 0.30$ on the bundled equity universe).

## Run time-series momentum and carry against SPY

`datasets.multi_asset_universe()` compiles 4 calendar years (`1,043` aligned daily return periods)
across `AAPL`, `AMZN`, `JPM`, `MSFT`, and `NVDA`, with `SPY` pre-registered as an external benchmark
so passing `benchmark="SPY"` (`{ benchmark: "SPY" }` in JavaScript, `.benchmark("SPY")` in Rust)
computes active alpha, beta, and tracking error without polluting tradable portfolio weights:

[trend-vs-spy.py](../../examples/your-first-multi-asset-backtest/trend-vs-spy.py)

With a `40`-bar momentum window, `0.25` carry blend, and `0.12` (`12%`) target annualized
volatility, `Strategy.trend_carry` finishes at \$1,013,405 net equity with an annualized Sharpe
ratio of `0.20`, Probabilistic Sharpe Ratio (`PSR`) of `65.7%`, and a controlled `4.22%` maximum
drawdown across the 2023–2026 macro pullbacks.

## Trade point-in-time earnings fundamentals

Cross-sectional equity backtests suffer severe look-ahead bias if Q1 earnings (`period_end_ns`
March 31) are traded before the 10-Q filing actually hits EDGAR (`known_at_ns` mid-May).
`Strategy.pit_factor` ranks assets strictly on disclosures where $\text{known\_at\_ns} \le t$, going
long the top quantile and short the bottom quantile:

[pit-earnings-yield.py](../../examples/your-first-multi-asset-backtest/pit-earnings-yield.py)

Sorting on Point-in-Time `eps` (`quantile_fraction = 0.25`, dollar-neutral `gross_leverage = 1.0`)
earns \$1,022,701 final equity (`0.10` Sharpe, `15.13%` max drawdown) after paying \$47,314 in
cumulative transaction and square-root impact costs.

> [!WARNING]
> Always evaluate Probabilistic Sharpe Ratio (`PSR`) alongside raw Sharpe. When you compare multiple
> parameter sets or strategy families, use `Universe.compare` to penalize selection bias via the
> Deflated Sharpe Ratio (`DSR`) and `CSCV / PBO`.
