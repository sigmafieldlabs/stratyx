---
description: Audit multi-trial strategy sweeps with Universe.compare using Probabilistic Sharpe Ratio, Bailey-Lopez de Prado Deflated Sharpe Ratio and CSCV Probability of Backtest Overfitting.
learn: microstructure/5.1
numbers: [2014, 2016]
---

# Run overfitting-aware strategy tournaments

Testing dozens of lookback windows or entry thresholds and publishing only the highest Sharpe ratio guarantees selection bias: even across pure white-noise strategies, the maximum in-sample Sharpe grows with $\sqrt{2 \ln M}$ across $M$ trials. `Universe.compare` evaluates all candidate strategies under identical transaction costs and applies two institutional multiple-testing corrections: Bailey and López de Prado (2014) **Deflated Sharpe Ratio (`DSR`)** and Bailey, Borwein, López de Prado and Zhu (2016) **Combinatorially Symmetric Cross-Validation (`CSCV`)** Probability of Backtest Overfitting (`PBO`).

## Adjust for multiple testing with PSR and Deflated Sharpe

For a single candidate with non-annualized sample Sharpe $\widehat{\text{SR}}$ over $T$ return observations, skewness $\hat{\gamma}_3$, and kurtosis $\hat{\gamma}_4$, the **Probabilistic Sharpe Ratio (`PSR`)** adjusts for non-Normal fat tails against benchmark $\text{SR}^*$:

$$
\text{PSR}(\text{SR}^*) = \Phi\!\left( \frac{(\widehat{\text{SR}} - \text{SR}^*)\sqrt{T - 1}}{\sqrt{1 - \hat{\gamma}_3 \widehat{\text{SR}} + \frac{\hat{\gamma}_4 - 1}{4}\widehat{\text{SR}}^2}} \right)
$$

When $M$ trials with cross-trial Sharpe dispersion $\hat{\sigma}_{\text{SR}}$ are searched, **Deflated Sharpe Ratio (`DSR`)** raises the hurdle $\text{SR}^*$ to the expected maximum Sharpe of $M$ independent noise trials:

$$
\text{SR}^*_M = \hat{\sigma}_{\text{SR}} \left[ (1 - \gamma_{\text{EM}}) \Phi^{-1}\!\left(1 - \frac{1}{M}\right) + \gamma_{\text{EM}} \Phi^{-1}\!\left(1 - \frac{1}{M e}\right) \right]
$$

[six-trial-dsr-tournament.py](../../examples/compare-strategies-honestly/six-trial-dsr-tournament.py)

Across six candidates spanning `TSMOM + Carry` (`5d`, `15d`, `40d`), `Kalman Pairs` (`1.6z`, `2.1z`), and `PIT EPS L/S` over 1,043 daily bars on `datasets.multi_asset_universe()`, `Kalman 2.1z` ranks first with a 0.25 net Sharpe (+0.95% `CAGR`). Looked at in isolation against zero, its single-trial `PSR` appears encouraging at 69.3%; once penalised for searching across 6 trials, `DSR` drops to 27.8%, and `CSCV` estimates a 72.6% Probability of Backtest Overfitting (`PBO`) across 252 symmetric partitions—warning that picking `Kalman 2.1z` on full-sample Sharpe alone is statistically fragile.

## Diagnose parameter-grid rankings with CSCV and PBO

`CSCV` partitions the $T \times M$ candidate return matrix into $S$ chronological blocks (for $T = 543$, $S = 10$ blocks yielding $\binom{10}{5} = 252$ train/test combinations). In each split, it finds the in-sample winner $m^*$, computes its out-of-sample relative rank $\bar{\omega} \in (0, 1)$, and maps rank degradation into a performance-decay logit $\lambda_c = \ln\!\big(\bar{\omega} / (1 - \bar{\omega})\big)$. **`PBO`** is the empirical fraction of splits where $\lambda_c \le 0$ (meaning the in-sample winner finishes below the median out-of-sample):

$$
\text{PBO} = \frac{1}{\binom{S}{S/2}} \sum_{c} \mathbb{I}(\lambda_c \le 0)
$$

[pbo-overfit-audit.py](../../examples/compare-strategies-honestly/pbo-overfit-audit.py)

Sweeping six `Strategy.trend_carry` lookbacks (`3d`, `5d`, `8d`, `12d`, `18d`, `25d`) over the mean-reverting `datasets.rates_credit_rv_universe()` illustrates why `DSR` and `PBO` must be read **together**: `pbo` is only `4.8%` with a high `0.748` mean out-of-sample relative rank across all 252 splits (because `Sweep 12d` consistently loses *less* than faster trend lookbacks), yet top net Sharpe is `-1.21` and top `DSR` is `0.9%`! Low `PBO` confirms **ranking stability** across folds, while `DSR` confirms whether the winning strategy actually clears zero after costs and multiple-testing penalties.

> [!IMPORTANT]
> Require **both** high Deflated Sharpe (`DSR > 80%`) **and** low overfitting probability (`PBO < 25%`) before promoting a candidate from research tournament to capital allocation.
