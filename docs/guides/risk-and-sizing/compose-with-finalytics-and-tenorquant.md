---
description: Audit Stratyx's 16 canonical strategy templates and feed external Finalytics portfolio weights and TenorQuant implied-volatility smiles into execution and simulation.
learn: microstructure/5.2
---

# Bridge portfolio targets and derivatives valuation

Stratyx is the market-microstructure, execution, market-making, and live OEMS engine inside the SigmaField quantitative stack. Upstream portfolio construction engines such as **Finalytics** (conic `Min-CVaR`, `HRP`, Black–Litterman, factor attribution) and fixed-income/derivatives libraries such as **TenorQuant** (yield curves, SABR/Heston vol surfaces, exotic payoffs) plug into Stratyx through clean, zero-coupling data and trait boundaries—while Stratyx also ships standalone solvers so every workflow runs with zero external dependencies.

## Audit the 16 canonical strategy templates

Before wiring an external model, inspect the built-in template catalog via `strategy_templates()` (`strategyTemplates()` in JavaScript, `canonical_strategy_templates()` in Rust). Every template pairs a validated `StrategySpec` JSON configuration with tunable IDE parameter bounds and complete starter source code across four institutional archetypes and three execution clock regimes (`HFT`, `MFT`, `LFT`).

[template-catalog-audit.py](../../examples/compose-with-finalytics-and-tenorquant/template-catalog-audit.py)

The `16` canonical templates span `3` `agency_execution` schedulers, `5` `market_making` engines, `5` `proprietary_alpha` relative-value models, and `3` `machine_learning` / action-shielded RL policies, distributed across `6` nanosecond `HFT` L3 kernels, `8` intraday multi-clock `MFT` strategies, and `2` cross-sectional `LFT` factor pipelines.

## Feed external target weights and implied-vol quotes

Two decoupled bridge patterns connect upstream research models directly to Stratyx simulation and execution:

1. **Portfolio target bridge (`Finalytics` $\to$ `Universe.backtest_weights` / `PortfolioTargetSource`):** An external optimizer solves period-by-period target weights $W \in \mathbb{R}^{T \times N}$ (or implements `PortfolioTargetSource::target_allocations(as_of_ns)` in Rust). Passing $W$ into `Universe.backtest_weights` subjects those frictionless weights to realistic linear spread/commission costs plus square-root market impact:
   $$
   \text{Cost}_t = \sum_{i=1}^{N} \left( c_{\text{lin}}\,|\Delta w_{t,i}|\,E_t + Y\,\sigma_i\,E_t \sqrt{\frac{|\Delta w_{t,i}|\,E_t}{\text{ADV}_i}} \right)
   $$
2. **Volatility surface bridge (`TenorQuant` $\to$ `calibrate_svi_smile` / `VolSurfaceSource`):** An upstream derivatives desk supplies raw option-chain `(strike_ticks, implied_vol)` quotes or implements `VolSurfaceSource::implied_vol(...)` for `OptionsChainQuoter`. Stratyx fits Gatheral's raw Stochastic Volatility Inspired (`SVI`) total implied variance $w(k) = \sigma_{\text{BS}}^2(k)\,T$ in log-moneyness $k = \ln(K / F)$:
   $$
   w(k) = a + b\!\left(\rho(k - m) + \sqrt{(k - m)^2 + \sigma^2}\right)
   $$
   enforcing strict variance positivity $a + b\sigma\sqrt{1 - \rho^2} > 0$ and Roger Lee's asymptotic wing-slope bound $b(1 + |\rho|) \le 4$ to prevent static butterfly and calendar arbitrage.

[external-target-weights.py](../../examples/compose-with-finalytics-and-tenorquant/external-target-weights.py)

Both bridges execute deterministically in a single pass:

- **Target-Weight Bridge:** Alternating every `63` trading days between an upstream growth allocation (`[0.22, 0.20, 0.14, 0.22, 0.22]`) and a defensive `Min-CVaR` tilt (`[0.18, 0.12, 0.34, 0.26, 0.10]`) compounds `$1,000,000` initial equity to `$2,239,371.96` (`1.41` net Sharpe, `14.82%` max drawdown) after deducting `$87,334.29` in turnover and square-root market-impact friction against the `SPY` benchmark.
- **SVI Vol-Surface Bridge:** Calibrating five external `0.25`-year option quotes around a `$185` (`18,500`-tick) forward produces an arbitrage-free negatively skewed equity smile evaluating cleanly at intermediate strikes: `$175` put-wing `IV = 24.54%`, `$185` at-the-money `IV = 22.38%`, and `$195` call-wing `IV = 20.14%`.

> [!NOTE]
> `calibrate_svi_smile` (`calibrateSviSmile`) expects forward and strike coordinates in integer-scaled tick units matching `PriceTicks` (for example `18500.0` for `$185.00` at `$0.01` penny ticks) so the calibrated `SviSmileSurface` plugs directly into fixed-point `OptionsChainQuoter` engines without floating-point tick rounding drift.
