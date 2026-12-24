# Backtests and overfitting controls

## Causal transaction-cost and square-root impact accounting

In multi-asset backtesting (`Universe::backtest`, `Universe::compare`, `Universe::walk_forward`),
rebalancing from drifted portfolio weights $w_{t^-, i}$ to target weights $w_{t, i}$ at period
equity $E_t$ incurs three institutional friction layers:

1. **Proportional spread + fee cost:** $c_{\text{lin}}\sum_{i=1}^{N} |\Delta w_{t,i}|$, where
   $c_{\text{lin}}$ is half-spread plus explicit brokerage/exchange commission.
2. **Empirical square-root metaorder market impact:**
   $$
   c_{\text{impact}, t} = \sum_{i=1}^{N} |\Delta w_{t,i}| \cdot Y\,\sigma_{t,i}\sqrt{\frac{|\Delta w_{t,i}|\,E_t}{\text{ADV}_{t,i}}}
   $$
   penalizing large notional trades relative to each asset's Average Dollar Volume (`ADV`) so
   capacity limits emerge endogenously.
3. **Short-borrow and funding carry:** Deducted per period on gross/short holdings.

---

## Probabilistic Sharpe (`PSR`) & Deflated Sharpe Ratio (`DSR`)

Because finite-sample return skewness $\hat{\gamma}_3$ and kurtosis $\hat{\gamma}_4$ inflate the
standard error of an observed non-annualized Sharpe ratio $\widehat{\text{SR}}$, Bailey & López de
Prado (2012, 2014) define the **Probabilistic Sharpe Ratio** against benchmark $\text{SR}^*$:

$$
\text{PSR}(\text{SR}^*) = \Phi\!\left(
\frac{(\widehat{\text{SR}} - \text{SR}^*)\sqrt{T - 1}}
{\sqrt{1 - \hat{\gamma}_3\,\widehat{\text{SR}} + \frac{\hat{\gamma}_4 - 1}{4}\,\widehat{\text{SR}}^2}}
\right)
$$

When selecting the winner among $M$ tested strategy trials with cross-trial Sharpe variance
$V[\{\widehat{\text{SR}}_m\}]$, the **Deflated Sharpe Ratio (`DSR`)** replaces $\text{SR}^*$ with
the expected maximum Sharpe ratio under the null hypothesis of pure noise (False Strategy Theorem):

$$
\text{SR}_0^* = \sqrt{V[\{\widehat{\text{SR}}_m\}]}\left(
(1 - \gamma_{\text{EM}})\,\Phi^{-1}\!\left(1 - \frac{1}{M}\right)
+ \gamma_{\text{EM}}\,\Phi^{-1}\!\left(1 - \frac{1}{M e}\right)
\right)
$$

where $\gamma_{\text{EM}} \approx 0.57721566$ is the Euler–Mascheroni constant, and sets
$\text{DSR} = \text{PSR}(\text{SR}_0^*)$.

---

## `CSCV` Probability of Backtest Overfitting (`PBO`)

Given an $T \times M$ return matrix across $M \ge 2$ candidate strategies (`Universe::compare`),
Combinatorially Symmetric Cross-Validation (`CSCV`, Bailey et al. 2017) partitions time into $S$
even blocks (e.g. $S = 8$ or $16$) and forms all $\binom{S}{S/2}$ disjoint training sets $J$ and
complement out-of-sample test sets $\bar{J}$:

1. Find the in-sample winner $m^*(J) = \arg\max_m \text{SR}_J(m)$.
2. Compute its relative out-of-sample rank $\bar{\omega}_c \in (0, 1)$ in $\bar{J}$ and logit
   $\lambda_c = \ln\!\frac{\bar{\omega}_c}{1 - \bar{\omega}_c}$.
3. **Probability of Backtest Overfitting:**
   $$
   \text{PBO} = \frac{1}{\binom{S}{S/2}}\sum_{c} \mathbb{I}[\lambda_c \le 0]
   $$
   i.e., the empirical probability that the in-sample optimal trial underperforms the median
   strategy out of sample.

---

## Out-of-sample Walk-Forward validation (`Universe::walk_forward`)

`ValidationSplitMode` chains strictly causal out-of-sample evaluation folds:

- **`Holdout { train_periods }`:** Single chronological split `[0..train)` -> `[train..T)`.
- **`RollingWalkForward { train_periods, test_periods }`:** Sliding fixed-width window refitting
  candidate selection on `[k*test .. k*test + train)` and trading out-of-sample on
  `[k*test + train .. (k+1)*test + train)`.
- **`AnchoredWalkForward { initial_train_periods, test_periods }`:** Expanding window anchored at
  $t = 0$.

Stitched out-of-sample returns are compounded into one continuous OOS equity curve and scored by the
**Sharpe Retention Ratio** $\text{SR}_{\text{OOS}} / \overline{\text{SR}}_{\text{IS}}$.
