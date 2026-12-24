# Options smiles and DeFi AMMs

## Gatheral Raw-SVI implied-volatility calibration

For forward price $F_T$, time to expiry $T > 0$, and log-moneyness $k = \ln(K / F_T)$, Gatheral's
Stochastic Volatility Inspired (`SVI`) parameterization models total implied variance
$w(k) = \sigma_{\text{imp}}^2(k)\,T$ via five parameters $(a, b, \rho, m, \sigma_{\text{svi}})$:

$$
w(k) = a + b\left(\rho (k - m) + \sqrt{(k - m)^2 + \sigma_{\text{svi}}^2}\right)
$$

subject to $b \ge 0$, $|\rho| < 1$, $\sigma_{\text{svi}} > 0$, minimum variance
$a + b\,\sigma_{\text{svi}}\sqrt{1 - \rho^2} \ge 0$, and Roger Lee wing-slope bounds
$b(1 + |\rho|) \le 2$ ensuring absence of butterfly static arbitrage in the wings.
`SviSmileSurface::calibrate_from_chain` fits $(a, b, \rho, m, \sigma_{\text{svi}})$ across observed
$(K_i, \sigma_i)$ chain quotes and implements `VolSurfaceSource` directly.

---

## Barone–Adesi & Whaley (1987) American early-exercise pricing

Listed equity and single-stock options settle American-style. Given spot $S$, strike $K$, risk-free
rate $r$, continuous dividend/convenience yield $q$, and volatility $\sigma$, the value of an
American option decomposes into its Black–Scholes–Merton European value plus the early-exercise
premium:

$$
V_{\text{Amer}}(S) =
\begin{cases}
v_{\text{Euro}}(S) + A_2 (S / S^*)^{q_2} & \text{if } S < S^* \text{ (Call, } q > 0\text{)} \\
S - K & \text{if } S \ge S^*
\end{cases}
$$

(and symmetrically $S > S^{**}$ vs $S \le S^{**}$ for American puts), where the critical exercise
boundary $S^*$ is solved by damped Newton–Raphson iteration on the smooth-pasting tangency condition
at $S^*$. When $r > 0$ and $q \le 0$, early call exercise is suboptimal and the pricing formula
reduces analytically to European Black–Scholes.

---

## `Uniswap v3` concentrated liquidity and Loss-Versus-Rebalancing (`LVR`)

A concentrated-liquidity range $[P_a, P_b]$ with liquidity $L > 0$ holds real token reserves
$(x, y)$ at marginal spot price $P \in [P_a, P_b]$ governed by:

$$
(x + L / \sqrt{P_b})(y + L\sqrt{P_a}) = L^2 \implies
x(P) = L\left(\frac{1}{\sqrt{P}} - \frac{1}{\sqrt{P_b}}\right), \quad
y(P) = L\left(\sqrt{P} - \sqrt{P_a}\right)
$$

Swaps traverse discrete initialized tick boundaries $P(i) = 1.0001^i$ inside `ConcentratedAmmPool`,
adding or subtracting net boundary liquidity $\Delta L_i$ whenever $\sqrt{P}$ crosses an initialized
tick.

### LP delta, gamma and pathwise `LVR`

The unhedged LP position's option-equivalent base-asset exposure (`lp_delta`) inside $[P_a, P_b]$ is
$\Delta_{\text{LP}}(P) = x(P) = L(P^{-1/2} - P_b^{-1/2})$, with negative concavity
$\Gamma_{\text{LP}}(P) = -\frac{1}{2} L P^{-3/2} < 0$.

Following Milionis, Moallemi, Roughgarden & Zhang (2022), instantaneous **Loss-Versus-Rebalancing
(`LVR`)** measures the adverse-selection arbitrage cost surrendered to arbitrageurs compared to a
continuously delta-rebalanced CEX portfolio:

$$
\mathrm{d}\text{LVR}_t = \frac{1}{2}\,\big|\Gamma_{\text{LP}}(P_t)\big|\,\sigma_t^2\,P_t^2\,\mathrm{d}t
= \frac{L\,\sigma_t^2\,\sqrt{P_t}}{4}\,\mathrm{d}t \quad (P_t \in [P_a, P_b])
$$

`LvrTracker` and `simulate_concentrated_amm` accumulate pathwise realized `LVR` across every spot
move so LPs can audit net economic profitability $\text{Fees}_{\text{LP}} - \text{LVR}$ alongside
CEX perpetual delta-hedging bands.
