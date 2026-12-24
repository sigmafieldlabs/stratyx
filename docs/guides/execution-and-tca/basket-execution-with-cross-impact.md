---
description: Solve coupled multi-asset Almgren-Chriss basket schedules with symmetric cross-impact and covariance matrices, and compare unhedged liquidation against market-neutral unwinds.
learn: microstructure/2.2
---

# Execute a multi-asset basket with cross-impact

Slicing each leg of a correlated portfolio independently ignores two cross-asset forces: selling one semiconductor or mega-cap tech stock pushes correlated peers lower through cross-impact, and holding correlated legs together compounds factor timing variance. `OrderMandate.solve_basket` (`OrderMandate.solveBasket` in JavaScript, `OrderMandate::solve_basket` in Rust) solves the coupled $K$-asset matrix Almgren-Chriss boundary-value problem simultaneously.

## Liquidate a correlated three-asset basket

Let $\mathbf{x}_k \in \mathbb{R}^K$ denote remaining share inventory at step $k$ and $\mathbf{n}_k = \mathbf{x}_{k-1} - \mathbf{x}_k$ the child trade vector over interval $\Delta t$. Given a symmetric positive-definite temporary cross-impact matrix $\mathbf{H}$ and per-second price covariance matrix $\mathbf{\Sigma}$, the coupled desk objective minimises:

$$
\min_{\{\mathbf{x}_k\}} \; \sum_{k=1}^{N} \left( \frac{1}{\Delta t} \mathbf{n}_k^\top \mathbf{H} \mathbf{n}_k + \lambda \Delta t \, \mathbf{x}_k^\top \mathbf{\Sigma} \mathbf{x}_k \right)
$$

subject to $\mathbf{x}_0 = \mathbf{q}_0$ and $\mathbf{x}_N = \mathbf{0}$. Off-diagonal entries $H_{ij} > 0$ penalise simultaneous aggressive trading in co-moving names, while $\Sigma_{ij} > 0$ rewards shedding common factor exposure rapidly.

[coupled-basket-liquidation.py](../../examples/basket-execution-with-cross-impact/coupled-basket-liquidation.py)

On a long liquidation of +12,000.0 `AAPL`, +8,000.0 `MSFT`, and +15,000.0 `NVDA` over 900 seconds (6 slices at $\lambda = 1.0 \times 10^{-4}$), the matrix solver coordinates Slice 1 trades (+9,553.7 `AAPL`, +7,150.8 `MSFT`, and +11,552.2 `NVDA`) for an expected cross-impact cost of \$100,532.89 and coupled trajectory standard risk of \$63,729.24. Notice the mid-horizon row at 450 seconds: `MSFT` briefly crosses to -160.5 shares as a dynamic interior cross-hedge against the slower-unwinding +143.6 `AAPL` and +232.5 `NVDA` residuals before all three legs close at 0.0.

> [!IMPORTANT]
> `OrderMandate.solve_basket` validates that $\mathbf{H}$ is symmetric positive-definite and $\mathbf{\Sigma}$ is symmetric positive-semidefinite. Asymmetric cross-impact matrices allow round-trip price-manipulation arbitrage cycles and are rejected with a structured `ValidationError`.

## Compare unhedged liquidation against a hedged long-short unwind

When a portfolio enters execution already hedged across correlated shorts, factor covariance cancels naturally, allowing the solver to slow down child orders and save substantial temporary impact.

[hedged-pair-unwind.py](../../examples/basket-execution-with-cross-impact/hedged-pair-unwind.py)

Liquidating +12,000.0 `AAPL` unhedged (`[12000, 0, 0]`) carries \$22,660.40 of trajectory risk standard deviation. Unwinding the same +12,000.0 `AAPL` leg alongside correlated short hedges of -7,500.0 `MSFT` and -4,500.0 `NVDA` cuts trajectory standard risk to \$15,363.97. Because the long and short legs offset market beta throughout the 900-second window, Slice 1 trades roughly half of each position (+6,423.6 `AAPL`, -3,673.3 `MSFT`, and -2,692.0 `NVDA`), keeping expected total cross-impact cost down to \$11,490.68.
