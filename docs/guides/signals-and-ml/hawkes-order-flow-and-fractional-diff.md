---
description: Calibrate self-exciting exponential Hawkes arrival parameters via exact O(N) Ozaki maximum likelihood and trade stationary fractionally differentiated features.
learn: microstructure/4.3
numbers: [1971, 1979, 2018]
---

# Fit Hawkes intensities and stationary features

High-frequency trade arrivals and price series violate two standard statistical assumptions: trades arrive in self-exciting bursts rather than memoryless Poisson intervals, and raw log-prices are non-stationary while first-differenced returns discard long-horizon trend memory. Stratyx addresses arrival clustering with Hawkes (1971) point processes calibrated via Ozaki (1979) exact $O(N)$ recursion, and preserves price memory via López de Prado (2018) fractional differentiation.

## Calibrate order-flow clustering with Ozaki Hawkes MLE

A univariate exponential Hawkes process models conditional arrival intensity $\lambda(t)$ as a baseline exogenous rate $\mu > 0$ plus exponentially decaying self-excitation from every prior arrival $t_i < t$:

$$
\lambda(t) = \mu + \sum_{t_i < t} \alpha \, e^{-\beta (t - t_i)}, \qquad \eta = \frac{\alpha}{\beta} \in [0, 1)
$$

The **branching ratio** $\eta = \alpha / \beta$ measures the expected number of child orders triggered directly by each parent event (and equals the fraction of total order flow generated endogenously by clustering). By exploiting the Markovian recursion $A_i = e^{-\beta (t_i - t_{i-1})}(1 + A_{i-1})$, `fit_hawkes` (`fitHawkes` in JavaScript, `fit_hawkes_mle` in Rust) evaluates the exact point-process log-likelihood and analytical gradient in $O(N)$ time:

$$
\ell(\mu, \alpha, \beta) = \sum_{i=1}^{N} \ln(\mu + \alpha A_i) - \mu T - \frac{\alpha}{\beta} \sum_{i=1}^{N} \left(1 - e^{-\beta (T - t_i)}\right)
$$

[hawkes-clustering-mle.py](../../examples/hawkes-order-flow-and-fractional-diff/hawkes-clustering-mle.py)

On 128 synthetic arrival timestamps grouped into 32 four-event micro-bursts (`0 ms`, `7.8125 ms`, `15.625 ms`, and `31.25 ms` separated by 1.0-second quiet intervals), `fit_hawkes` recovers a baseline exogenous arrival rate `baseline_mu = 1.1266` events/sec, rapid jump excitation `excitation_alpha = 56.4107` against fast memory decay `decay_beta = 76.6623` ($\text{s}^{-1}$), and an endogenous `branching_ratio = 0.7358` (`log_likelihood = 223.02`)—confirming that roughly three-quarters of arrivals stem from intra-burst self-excitation (`3` child events out of every `4`-event cluster).

> [!IMPORTANT]
> Check timestamp units when crossing language boundaries: Python `fit_hawkes(timestamps_ns)` and Rust `fit_hawkes_mle(&[UnixNanos])` take integer Unix nanoseconds, whereas JavaScript `fitHawkes(timestampsSec)` accepts floating-point seconds (since standard JavaScript `Number` loses integer precision above $2^{53} - 1 \approx 9 \times 10^{15}$ ns).

## Combine fractional differentiation with order-flow features

Integer differencing ($d = 1$) turns log-prices stationary at the cost of wiping out low-frequency valuation memory, whereas raw prices ($d = 0$) cause spurious machine-learning regressions. Fractional differentiation applies the binomial operator $(1 - B)^d$ for $d \in (0, 1)$:

$$
\tilde{p}_t = \sum_{k=0}^{K} w_k p_{t-k}, \qquad w_0 = 1, \quad w_k = -w_{k-1} \frac{d - k + 1}{k}
$$

Inside `Runner.backtest`, `MlModelSpec.walk_forward_ridge_gbdt` exposes `"frac_diff_close"` alongside `"ofi_zscore"` so a rolling regressor can blend stationary trend memory with real-time queue pressure.

[frac-diff-ml-signal.py](../../examples/hawkes-order-flow-and-fractional-diff/frac-diff-ml-signal.py)

Across 359 hourly `NVDA` bars (`2025-01-02` to `2025-04-30`), `FracDiffSignal` retrains every 15 bars over a 60-bar causal window (`target_horizon_bars = 4`, `purge_embargo_bars = 4`), scales exposure inversely with 20-bar annualized volatility (`ctx.rolling_vol`), and executes only when predicted 4-bar alpha exceeds `1.5x` round-trip spread and fee cost via `Execution.AlmgrenChriss`. The strategy generates +15.48% net return (\$288.7K ending equity, +92.81% annualized `CAGR`) with a 3.21 Sharpe ratio (93.3% `PSR`) and -11.51% maximum drawdown.
