---
description: Compute closed-form Almgren-Chriss hyperbolic inventory trajectories across risk aversion and compare alpha-tilted schedules against Obizhaeva-Wang transient order-book resilience.
learn: microstructure/2.2
numbers: [2000, 2013]
---

# Optimise Almgren-Chriss and Obizhaeva-Wang schedules

Benchmark schedules like `TWAP` and `VWAP` ignore the trader's urgency and the limit order book's recovery speed. Optimal execution models derive the child-order trajectory $x(t)$ directly from market microstructure dynamics: Almgren and Chriss (2000) trade off permanent/temporary impact against diffusive price variance, whereas Obizhaeva and Wang (2013) model the order book as a resilient supply reservoir that refills exponentially after each sweep.

## Sweep risk aversion across the Almgren-Chriss frontier

Given parent quantity $Q$, horizon $T$, arithmetic volatility $\sigma$, temporary linear impact $\eta$, and variance risk aversion $\lambda > 0$, the Almgren-Chriss mean-variance objective

$$
\min_{x(t)} \; \mathbb{E}[\text{IS}] + \lambda \, \mathrm{Var}[\text{IS}]
$$

admits the closed-form hyperbolic inventory schedule returned by `almgren_chriss_schedule` (`almgrenChrissSchedule` in JavaScript, `almgren_chriss_inventory_schedule` in Rust):

$$
x(t_k) = Q \frac{\sinh\!\big(\kappa (T - t_k)\big)}{\sinh(\kappa T)}, \qquad \kappa \approx \sqrt{\frac{\lambda \sigma^2}{\eta}}
$$

As urgency $\kappa$ approaches zero, $x(t)$ collapses to linear `TWAP`; as $\lambda$ increases, curvature $\kappa$ front-loads execution to shed unhedged inventory variance early.

[risk-aversion-sweep.py](../../examples/almgren-chriss-and-transient-impact/risk-aversion-sweep.py)

Across a 6-step standalone schedule for 50,000 shares over 30 minutes, raising $\lambda$ from `1e-6` to `1e-4` and `5e-4` lifts the first-step liquidation share from `19.5%` (22,946 shares remaining at mid-horizon) to `75.3%` (750 shares at mid-horizon) and `95.6%` (4 shares at mid-horizon). On the 10-slice `datasets.execution_mandate()` frontier (\$9,250,000 notional at \$185.00), that same sweep traces the classic cost-versus-risk trade-off: expected shortfall rises from 7.68 bps to 14.35 bps and 21.96 bps while timing standard deviation drops from 21.01 bps to 6.27 bps and 2.03 bps.

## Compare alpha drift against transient book resilience

Two desk realities modify the baseline hyperbolic curve:

1. **Short-horizon alpha drift ($\alpha \ne 0$).** When a directional signal predicts favourable drift against a buy order ($\alpha > 0$), `ExecMethod.almgren_chriss(risk_aversion_lambda, alpha_drift)` accelerates early slices to capture price appreciation before it decays.
2. **Transient impact and book resilience ($\rho > 0$).** In `ExecMethod.obizhaeva_wang(resilience_rho)`, each trade displaces the shadow ask price, which then decays back toward equilibrium at exponential rate $\rho$:

$$
D_t = \int_0^t e^{-\rho (t - s)} \, dX_s
$$

Unlike continuous-rate Almgren-Chriss schedules, the optimal Obizhaeva-Wang trajectory places discrete **block impulses** at both $t = 0$ and $t = T$ connected by constant-rate interior trading that matches the order book's refill speed $\rho$.

[transient-resilience-vs-ac.py](../../examples/almgren-chriss-and-transient-impact/transient-resilience-vs-ac.py)

Adding positive drift `0.004` to `Almgren-Chriss (λ=1e-4)` increases Slice 1 load from `56.8%` (28,414.5 shares) to `63.3%` (31,654.5 shares), compressing timing risk from 6.27 bps to 4.90 bps at 16.52 bps expected shortfall. By contrast, `Obizhaeva-Wang (ρ=0.18)` executes symmetric 10,405.4-share (`20.8%`) block trades at Slice 1 and Slice 10 while pacing interior slices at 3,648.6 shares, achieving the lowest expected shortfall in the comparison (8.32 bps).

> [!NOTE]
> Use `AlmgrenChriss` when executing alpha-driven parent orders with a clear urgency or signal-decay horizon. Prefer `ObizhaevaWang` for patient liquidity-seeking blocks in resilient electronic limit order books where temporary depth recovers between child slices.
