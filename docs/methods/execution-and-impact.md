# Optimal execution and impact

## Static benchmark schedules (`TWAP`, `VWAP`, `POV`)

For a parent order of size $X_0 > 0$ partitioned across $K$ discrete slices of duration
$\tau = T / K$:

- **`TWAP`:** Trades uniform child slices $n_k = X_0 / K$, leaving remaining inventory
  $x_k = X_0(1 - k/K)$.
- **`U-Shape VWAP` (`u_shape_curvature` $c \ge 0$):** Weights slice $k \in \{1, \dots, K\}$ with
  normalized midpoint $u_k \in [-1, +1]$ by the empirical intraday volume parabola
  $w_k \propto 1 + c\,u_k^2$, concentrating execution near the liquid market open and close.
- **`POV` (`target_rate` $\rho \in (0, 0.5]$):** Caps child execution at $n_k = \min(x_{k-1}, \rho V_k)$
  against realized market volume $V_k$.

---

## Almgren–Chriss (2000) mean–variance trajectory

Under arithmetic Brownian price dynamics with volatility $\sigma$, linear permanent impact $\gamma$,
and temporary impact $\eta$ per unit trading rate $v_k = n_k / \tau$, minimizing
$\mathbb{E}[\text{IS}] + \lambda_{\text{RA}}\operatorname{Var}[\text{IS}]$ yields the closed-form
hyperbolic inventory trajectory:

$$
x_k = X_0 \,\frac{\sinh\!\big(\kappa (T - t_k)\big)}{\sinh(\kappa T)}, \qquad
\cosh(\kappa \tau) - 1 = \frac{\lambda_{\text{RA}}\,\sigma^2\,\tau^2}{2\,\tilde{\eta}}
$$

where $\tilde{\eta} = \eta - \frac{1}{2}\gamma\tau > 0$ is the discrete-time effective temporary
impact. As $\lambda_{\text{RA}} \to 0^+$, $\kappa \to 0$ and the trajectory converges smoothly to
`TWAP`; larger $\lambda_{\text{RA}}$ front-loads execution with characteristic decay time
$1/\kappa$ to insure against adverse price drift. When short-term directional alpha drift
$\alpha \ne 0$ is supplied, the solver adds the analytical inhomogeneous drift tilt, accelerating or
delaying slices accordingly.

---

## Obizhaeva–Wang (2013) transient resilient order book

When limit-order book depth $1/\lambda_{\text{OW}}$ replenishes exponentially at resilience rate
$\rho > 0$ ($G(t - s) = \lambda_{\text{OW}} e^{-\rho(t - s)}$), trading exclusively in the interior
wastes initial and terminal resilience. The optimal schedule combines **discrete opening and closing
impulse trades** with a uniform interior trading rate:

$$
\Delta X_{\text{open}} = \Delta X_{\text{close}} = \frac{X_0}{\rho T + 2}, \qquad
\dot{x}_{\text{interior}} = -\frac{\rho X_0}{\rho T + 2}
$$

---

## Multi-asset basket execution with cross-impact (`solve_basket_execution`)

Liquidating or rebalancing a vector $\mathbf{x}_0 \in \mathbb{R}^N$ across $N$ correlated assets
minimizes:

$$
\min_{\{\mathbf{n}_1, \dots, \mathbf{n}_K\}} \;
\sum_{k=1}^{K} \left(
\frac{1}{\tau}\,\mathbf{n}_k^{\top} \mathbf{H}\,\mathbf{n}_k
+ \frac{1}{2}\,\mathbf{n}_k^{\top} \mathbf{\Gamma}\,\mathbf{x}_{k-1}
+ \lambda_{\text{RA}}\,\tau\,\mathbf{x}_k^{\top} \mathbf{\Sigma}\,\mathbf{x}_k
\right)
$$

where $\mathbf{H} \succ 0$ is the $N \times N$ symmetric temporary cross-impact matrix,
$\mathbf{\Gamma}$ is permanent cross-impact, and $\mathbf{\Sigma} \succeq 0$ is the asset return
covariance matrix. Stratyx solves the Euler–Lagrange two-point boundary system
$-\mathbf{H}(\mathbf{x}_{k+1} - 2\mathbf{x}_k + \mathbf{x}_{k-1}) + \lambda_{\text{RA}}\tau^2\mathbf{\Sigma}\mathbf{x}_k = \mathbf{0}$
exactly in $O(K N^3)$ time via a block-tridiagonal matrix Thomas sweep, naturally preserving factor
and pair hedges during liquidation.
