# Signals, econometrics and ML

## Microstructure order-flow signals (`OFI`, `VPIN`, Kyle's $\lambda$, Roll)

- **Order Flow Imbalance (`OFI`, Cont–Kukanov–Stoikov 2014):** Tracks net supply/demand shifts at
  the best bid and ask between consecutive book states $(k-1 \to k)$:
  $$
  e_k = \mathbb{I}[P_k^b \ge P_{k-1}^b]\,Q_k^b - \mathbb{I}[P_k^b \le P_{k-1}^b]\,Q_{k-1}^b
      - \mathbb{I}[P_k^a \le P_{k-1}^a]\,Q_k^a + \mathbb{I}[P_k^a \ge P_{k-1}^a]\,Q_{k-1}^a
  $$
  `MultiLevelOfi` extends $e_k$ across depth levels $m = 1 \dots M$ normalized by average level depth.
- **Volume-Synchronized Probability of Informed Trading (`VPIN`, Easley–López de Prado–O'Hara):**
  Partitions traded volume into equal-volume buckets of size $V_B$ and computes the rolling mean
  absolute order imbalance across $n$ buckets:
  $$
  \text{VPIN} = \frac{1}{n V_B}\sum_{\tau=1}^{n}\big|V_{\tau}^{\text{buy}} - V_{\tau}^{\text{sell}}\big| \in [0, 1]
  $$
- **Kyle's $\lambda$ & Roll spread:** `OnlineKyleLambda` regresses midprice changes $\Delta S_t$ on
  signed net order flow $\text{OFI}_t$ ($\Delta S_t = \lambda_{\text{Kyle}}\,\text{OFI}_t + \varepsilon_t$)
  with exponential forgetting; Roll's implied effective spread estimates
  $s_{\text{Roll}} = 2\sqrt{\max(0, -\operatorname{Cov}(\Delta p_t, \Delta p_{t-1}))}$.

---

## Johansen (1991) $N$-asset VECM cointegration & Kalman filtering

Given an $N$-dimensional $I(1)$ price vector $\mathbf{y}_t$, the Vector Error-Correction Model
(`VECM`) is:

$$
\Delta \mathbf{y}_t = \mathbf{\Pi}\,\mathbf{y}_{t-1} + \sum_{j=1}^{p-1}\mathbf{\Gamma}_j\,\Delta \mathbf{y}_{t-j} + \boldsymbol{\varepsilon}_t, \qquad \mathbf{\Pi} = \boldsymbol{\alpha}\boldsymbol{\beta}^{\top}
$$

`fit_johansen_cointegration` concentrates out the short-run lagged differences $\Delta \mathbf{y}_{t-j}$
by OLS, forms the residual moment matrices $\mathbf{S}_{00}, \mathbf{S}_{01}, \mathbf{S}_{11}$, and
solves the generalized eigenvalue problem
$|\mu\,\mathbf{S}_{11} - \mathbf{S}_{10}\mathbf{S}_{00}^{-1}\mathbf{S}_{01}| = 0$ for eigenvalues
$1 > \hat{\mu}_1 \ge \dots \ge \hat{\mu}_N \ge 0$, returning:

$$
\text{Trace}(r) = -T\sum_{i=r+1}^{N}\ln(1 - \hat{\mu}_i), \qquad
\lambda_{\max}(r) = -T\ln(1 - \hat{\mu}_{r+1})
$$

and the stationary cointegrating basket weights $\hat{\boldsymbol{\beta}}_1$. For online two-leg
tracking, `KalmanPairFilter` updates time-varying intercept and hedge ratio $\beta_t$ via a
linear-Gaussian state-space recursion with process noise $Q$ and observation noise $R$.

---

## Exact $O(N)$ Ozaki Hawkes MLE & fractional differentiation

- **Univariate exponential Hawkes process (`fit_hawkes_mle`):** Event arrival intensity
  $\lambda(t) = \mu + \sum_{t_i < t} \alpha\,e^{-\beta(t - t_i)}$ has branching ratio
  $n^* = \alpha / \beta < 1$ (fraction of order flow endogenously self-excited). Using Ozaki's
  recursive auxiliary variable $R(i) = e^{-\beta(t_i - t_{i-1})}(1 + R(i-1))$, Stratyx evaluates the
  exact log-likelihood:
  $$
  \mathcal{L}(\mu, \alpha, \beta) = \sum_{i=1}^{N}\ln\big(\mu + \alpha R(i)\big) - \mu T_N - \frac{\alpha}{\beta}\sum_{i=1}^{N}\big(1 - e^{-\beta(T_N - t_i)}\big)
  $$
  in $O(N)$ time per optimizer step.
- **Fractional differentiation:** Applies binomial weights $w_0 = 1$,
  $w_k = -w_{k-1}\frac{d - k + 1}{k}$ ($d \in (0, 1)$) truncated at threshold $\tau_w$, achieving
  return stationarity while retaining long-memory trend correlation lost by integer $d = 1$
  differencing.
- **Purged & embargoed walk-forward ML:** When forward target labels span $h$ bars
  ($y_t = (P_{t+h} - P_t)/P_t$), training windows terminate strictly at $t - h - \text{embargo}$,
  eliminating overlapping-horizon serial-correlation leakage (López de Prado 2018).
