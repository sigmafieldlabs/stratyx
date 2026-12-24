---
description: Extract net period returns from a multi-asset backtest and evaluate Historical VaR, Expected Shortfall, fourth-moment Cornish-Fisher VaR and downside ratios.
learn: microstructure/5.2
numbers: [95, 99]
---

# Measure tail VaR, CVaR and drawdown risk

Gaussian volatility and the classical Sharpe ratio treat upside rallies and left-tail liquidations symmetrically, and they ignore skewness and excess kurtosis. Institutional risk committees therefore pair return volatility with downside semi-deviation (`Sortino`), peak-to-trough drawdown efficiency (`Calmar`), full-distribution gain/loss mass (`Omega`), and tail quantile loss estimators (`VaR`, `CVaR`, and fourth-moment `Cornish-Fisher VaR`).

## Governing tail-risk and downside estimators

Given arithmetic period returns $\{r_1, \dots, r_T\}$ sampled at $N_{\text{yr}}$ periods per year relative to a per-period threshold $\tau$, `portfolio_risk_metrics` (`portfolioRiskMetrics` in JavaScript, `PortfolioRiskMetrics::from_returns` in Rust) evaluates:

1. **Sortino, Calmar, Omega, and Profit Factor:**
   $$
   \text{Sortino} = \frac{(\bar{r} - \tau)\sqrt{N_{\text{yr}}}}{\sqrt{\frac{1}{T}\sum_{t=1}^{T} \min(0, r_t - \tau)^2}},
   \qquad
   \Omega(\tau) = \frac{\sum_{t=1}^{T} \max(0, r_t - \tau)}{\sum_{t=1}^{T} \max(0, \tau - r_t)}
   $$
   while $\text{Calmar} = \text{CAGR} / \text{MaxDD}$ and $\text{Profit Factor} = \sum_{r_t > 0} r_t / \left|\sum_{r_t < 0} r_t\right|$.
2. **Non-parametric Historical `VaR` and `CVaR` (Expected Shortfall):** At confidence $\alpha \in \{0.95, 0.99\}$, Historical $\text{VaR}_{\alpha} = \max(0, -q_{1-\alpha})$ is the empirical lower $(1 - \alpha)$-quantile loss, and Expected Shortfall averages losses strictly inside the tail:
   $$
   \text{CVaR}_{\alpha} = \max\!\Big(\text{VaR}_{\alpha},\; -\mathbb{E}\big[r_t \;\big|\; r_t \le -q_{1-\alpha}\big]\Big)
   $$
3. **Fourth-moment Cornish–Fisher `VaR` (`99%`):** Adjusts the standard normal quantile $z = \Phi^{-1}(0.01) \approx -2.3263$ for sample skewness $\hat{S}$ and excess kurtosis $\hat{K}$:
   $$
   z_{\text{CF}} = z + \frac{z^2 - 1}{6}\hat{S} + \frac{z^3 - 3z}{24}\hat{K} - \frac{2z^3 - 5z}{36}\hat{S}^2,
   \qquad
   \text{VaR}_{0.99}^{\text{CF}} = \max\!\big(0,\; -(\hat{\mu} + z_{\text{CF}}\hat{\sigma})\big)
   $$

> [!NOTE]
> Stratyx reports `VaR` and `CVaR` as **positive single-period loss fractions** (printed below as percentages of equity), whereas the underwater drawdown series `underwater_drawdown_pct` is non-positive ($\le 0\%$) at every timestamp.

## Audit a strategy's tail distribution

Run a Kalman dynamic-beta pairs backtest against the `SPY` benchmark on the bundled multi-asset equity universe, then pass its net return vector directly to `portfolio_risk_metrics`.

[tail-var-and-cvar.py](../../examples/tail-risk-and-drawdown-analytics/tail-var-and-cvar.py)

Because the pairs strategy only enters when the spread Z-score breaches `1.75` and holds flat otherwise, active trading days cluster tightly (`7.2%` positive-return days out of all calendar bars) and produce leptokurtic returns with excess kurtosis `17.781`. That fat-tailed fourth moment pushes `99%` Cornish–Fisher `VaR` to `1.96%`—well above the empirical `99%` Historical `VaR` of `1.09%` and even above the `99%` Historical `CVaR` of `1.62%`. At the `95%` threshold, Historical `CVaR` (`0.86%`) is nearly four times Historical `VaR` (`0.22%`), exposing how sharply losses steepen once a mean-reversion spread widens toward its `4.0` stop-loss Z-score.

## Compare tail profiles across strategy archetypes

Two strategies with similar Sharpe ratios can carry radically different left-tail and drawdown liabilities. Evaluating `portfolio_risk_metrics` across candidate return streams exposes those structural trade-offs before capital allocation.

[strategy-risk-comparison.py](../../examples/tail-risk-and-drawdown-analytics/strategy-risk-comparison.py)

Reading across the desk comparison:

- **Kalman Pairs** achieves the highest `Sortino` (`0.19`), `Calmar` (`0.08`), and `Omega` (`1.05`), capping peak-to-trough drawdown at `6.36%`, but its episodic regime entries yield the highest Cornish–Fisher `99%` tail estimate (`1.96%`).
- **TSMOM + Carry** scales exposure to a `12%` target volatility floor (`0.12`) across five equities, keeping daily `99%` `CVaR` down to `0.14%` and max drawdown to `2.98%`, though choppy mean-reverting price action drags its `Omega` below unity (`0.91`).
- **PIT EPS Factor** remains continuously invested long/short across quarterly filings, suffering the deepest peak-to-trough drawdown (`15.13%`) and highest empirical `99%` `CVaR` (`1.89%`), while closer-to-Gaussian daily fluctuations keep its Cornish–Fisher `VaR` at `1.59%`.
