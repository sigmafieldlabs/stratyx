---
description: Build institutional buy and sell OrderMandate specifications and compare TWAP, U-shaped VWAP and Percentage-of-Volume execution schedules.
learn: microstructure/2.2
---

# Slice parent orders with TWAP, VWAP and POV

Executing an institutional block in a single aggressive sweep walks through deeper limit-order-book levels and leaks alpha to liquidity providers. Agency execution desks slice a parent `OrderMandate` into child intervals across a fixed horizon $T$, trading off temporary market impact against unexecuted price-drift risk.

`Feed.compare_execution` evaluates one or more `ExecMethod` schedules against the same parent mandate, returning child-order trajectories, expected Implementation Shortfall in basis points, timing-risk standard deviation, and an interactive SVG frontier report.

## Compare uniform TWAP against U-shaped VWAP

Time-Weighted Average Price (`ExecMethod.twap()`) divides total parent quantity $Q$ into $N$ equal slices $n_k = Q / N$. Volume-Weighted Average Price (`ExecMethod.vwap(u_shape_curvature)`) instead weights each slice by the empirical intraday equity volume smile:

$$
w_k \propto 1 + U \cdot \left(2 \frac{k - 0.5}{N} - 1\right)^2, \qquad n_k = Q \frac{w_k}{\sum_{j=1}^{N} w_j}
$$

Higher curvature $U > 0$ shifts child shares toward the liquid opening and closing auctions while lightening trading during the thin midday lull.

[twap-vs-vwap.py](../../examples/benchmark-schedules-twap-vwap-pov/twap-vs-vwap.py)

On a 50,000-share `AAPL` buy mandate at an arrival benchmark of \$185.00 (\$9,250,000 notional across 10 slices over 30 minutes), `TWAP` posts a uniform 5,000.0 shares per slice (`10.0%` initial load) for the lowest expected impact under constant temporary impact $\eta$ (7.66 bps expected shortfall, 22.13 bps timing standard deviation). `VWAP (U=1.4)` concentrates 7,298.2 shares (`14.6%`) into both the opening and closing slices while dropping midday Slice 5 to 3,467.9 shares, trimming timing standard deviation to 21.41 bps at 7.83 bps expected shortfall.

> [!TIP]
> Under strictly time-invariant linear temporary impact $\eta$, Jensen's inequality guarantees that uniform `TWAP` minimises expected temporary impact cost. `VWAP` becomes cheaper in live books whenever $\eta_t$ is inversely proportional to market volume $V_t$, making midday liquidity deeper in spread terms at the open and close.

## Cap market footprint with Percentage of Volume

Benchmarking to historical `VWAP` pre-commits to a static clock schedule. Percentage-of-Volume (`ExecMethod.pov(target_rate)`) specifies a participation rate $\gamma_{\text{POV}} \in (0, 0.8]$ so child volume scales dynamically with projected market turnover:

$$
n_k = \min\!\left(x_{k-1},\; \gamma_{\text{POV}} \cdot \widehat{V}_k\right)
$$

Here we evaluate a 40,000-share `AAPL` sell mandate (\$7,400,000 notional over 40 minutes in 8 slices) across `TWAP`, a `12%` participation cap, and `VWAP (U=1.4)`.

[pov-participation-cap.py](../../examples/benchmark-schedules-twap-vwap-pov/pov-participation-cap.py)

`POV (12%)` sits squarely between `TWAP` and `VWAP (U=1.4)` on the pre-trade frontier: it executes `16.0%` in Slice 1 (versus `12.5%` for `TWAP` and `17.7%` for `VWAP`), reaches the exact 20,000.0-share midpoint at Slice 4 by symmetry, and balances expected shortfall at 7.08 bps against 26.21 bps of timing risk.

> [!WARNING]
> Pure `POV` algorithms never trade when market volume dries up and accelerate aggressively during volume spikes. In production mandates, pair `POV` with a minimum completion floor and a hard price collar via `RiskPolicy` so flash-crash volume bursts do not force full liquidation at dislocated prices.
