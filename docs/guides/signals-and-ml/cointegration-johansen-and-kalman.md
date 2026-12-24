---
description: Estimate multi-leg Johansen VECM cointegrating ranks and eigenvectors on fixed-income basis series, and backtest rolling Johansen baskets and dynamic-beta Kalman pairs.
learn: microstructure/4.1
numbers: [1991, 95]
---

# Fit Johansen VECM baskets and Kalman spreads

Ordinary least-squares pair regressions break down in two common institutional settings: when a relative-value trade spans $N > 2$ legs (such as Treasury yields, `SOFR` OIS swaps, `CDX` credit indices, and cash corporate bonds), and when the hedge ratio $\beta_t$ drifts structurally across macro regimes. Stratyx provides Johansen (1991) Vector Error-Correction Model (`VECM`) maximum-likelihood estimation for multi-leg baskets alongside online Joseph-form Kalman filtering for time-varying pairs.

## Extract Johansen trace statistics and stationary basket weights

Given an $N$-asset price vector $\mathbf{y}_t$, the Johansen `VECM` decomposes first differences into a low-rank error-correction matrix $\mathbf{\Pi} = \boldsymbol{\alpha}\boldsymbol{\beta}^\top$ plus $p$ short-run autoregressive difference lags:

$$
\Delta \mathbf{y}_t = \boldsymbol{\mu} + \boldsymbol{\alpha}\boldsymbol{\beta}^\top \mathbf{y}_{t-1} + \sum_{j=1}^{p} \mathbf{\Gamma}_j \Delta \mathbf{y}_{t-j} + \boldsymbol{\varepsilon}_t
$$

Canonical correlations $1 > \hat{\lambda}_1 \ge \dots \ge \hat{\lambda}_N \ge 0$ between demeaned residuals of $\Delta \mathbf{y}_t$ and $\mathbf{y}_{t-1}$ yield the sequential **Trace statistic** for null hypothesis $H_0: \mathrm{rank}(\mathbf{\Pi}) \le r$:

$$
\mathrm{LR}_{\text{trace}}(r) = -M \sum_{i=r+1}^{N} \ln(1 - \hat{\lambda}_i)
$$

`fit_johansen` (`fitJohansen` in JavaScript, `fit_johansen_cointegration` in Rust) computes the eigenvalues, Trace and Maximum-Eigenvalue statistics against Osterwald-Lenum 95% critical values, and the unit-gross-leverage dominant stationary eigenvector $\mathbf{w}$.

[johansen-rates-basis.py](../../examples/cointegration-johansen-and-kalman/johansen-rates-basis.py)

On the four-leg rates-and-credit block (`UST10Y`, `SOFR10Y`, `CDXIG`, `IGCORP`) inside `datasets.rates_credit_rv_universe()` (544 daily close rows), `fit_johansen` rejects zero cointegration decisively (`trace0 = 93.68` versus the 95% critical value of `47.86`) and identifies `rank_95 = 2` independent stationary relationships—corresponding to the 10-year swap spread (`UST10Y` +0.183, `SOFR10Y` +0.335) balanced against the CDS-cash credit basis (`CDXIG` -0.416, `IGCORP` -0.067). Backtesting `Strategy.johansen_basket` with a 60-bar rolling refit window and `2.2` entry $z$-score illustrates how tight fixed-income basis spreads interact with 1.0 bps one-way transaction costs (-0.54% maximum drawdown, \$994.6K ending equity).

> [!WARNING]
> Full-sample Johansen eigenvectors estimated across all $T$ bars use future prices and must never be fed back into an in-sample price series as fixed weights. `Strategy.johansen_basket` re-estimates the `VECM` causally inside a trailing `lookback_bars` window at each bar close.

## Track drifting hedge ratios with a Kalman pair filter

When cointegration links two primary legs whose relative beta drifts over time, `Strategy.kalman_pairs` updates the latent hedge state $\beta_t$ online via recursive prediction and innovation steps:

$$
\beta_{t|t-1} = \beta_{t-1|t-1}, \qquad e_t = y_{1,t} - \beta_{t|t-1} y_{2,t}, \qquad z_t = \frac{e_t - \bar{e}_t}{\hat{\sigma}_{e,t}}
$$

Positions open when $|z_t| \ge z_{\text{entry}}$, mean-revert flat when $|z_t| \le z_{\text{exit}}$, and cut exposure if a structural break pushes $|z_t| \ge z_{\text{stop}}$.

[kalman-pairs-backtest.py](../../examples/cointegration-johansen-and-kalman/kalman-pairs-backtest.py)

Across 1,043 daily bars of `datasets.multi_asset_universe()` (`2023-01-03` to `2027-01-01`) with `entry_z = 1.9`, `exit_z = 0.4`, `stop_z = 4.2`, and `0.8` gross leverage, `Strategy.kalman_pairs` compounds to \$1.05M (+5.0% net after \$85,296.42 in linear and square-root impact costs) with a 0.34 annualized Sharpe (75.5% `PSR`), -3.79% maximum drawdown, and 0.00 realized beta against the `SPY` benchmark.
