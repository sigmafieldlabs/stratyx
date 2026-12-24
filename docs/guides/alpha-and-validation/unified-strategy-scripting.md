---
description: Author vendor-neutral initialize and on_data strategy scripts with auto-updated technical and Kalman indicators, two-stage Point-in-Time universe screening and denoised HRP optimization.
learn: microstructure/5.1
---

# Script strategies with initialize and on_data

`Runner.backtest` unifies single-asset microstructure, multi-leg relative value, and dynamic cross-sectional equity portfolios behind a single two-method lifecycle (`Strategy` in Python, `{ initialize, onData }` in JavaScript, `StrategyScript` in Rust):

- **`initialize(ctx)`** declares calendar boundaries, base cash, `ExecutionModel` margin and fee physics, instrument or `add_universe` subscriptions, and zero-borrow stateful indicators (`ema`, `rsi`, `bollinger`, `kalman_spread`, `ofi`, `vpin`, `svi_surface`, `add_ml_model`).
- **`on_data(ctx, data)`** receives causally updated indicator handles and a read-only `DataSlice`, emitting execution-aware portfolio commands (`Execution.AlmgrenChriss`, `Execution.Vwap`, `Execution.Twap`, `Execution.PostOnlyPeg`).

## Combine technical indicators with an online Kalman spread

Indicators registered on `SetupContext` advance automatically prior to every `on_data` step and expose `.is_ready` (`isReady` in JavaScript) so strategies never trade uninitialised warm-up bars.

[multi-indicator-script.py](../../examples/unified-strategy-scripting/multi-indicator-script.py)

Over 519 daily sessions (`2024-01-03` to `2025-12-31`) on \$500,000.00 initial capital, `MultiIndicatorScript` combines a 20-day `EMA` trend filter, 14-day Wilder `RSI` (`72.0` overbought ceiling), 20-day `2.0`-sigma Bollinger `%B` (`0.95` upper-band brake), and an online `AAPL`–`MSFT` `kalman_spread` ($\pm 1.2$ $z$-score overlay) executed via `Execution.AlmgrenChriss`. Keeping opposing pair legs hedged holds maximum drawdown to -2.96% (`CDaR95` 2.61%) while growing equity to \$542,321.00 (+8.5% net after \$34.4K in spread and impact friction, -0.02 Sharpe against the cash hurdle).

## Screen a two-stage Point-in-Time universe into denoised HRP weights

Institutional equity strategies rarely trade a static ticker list. `ctx.add_universe` (`ctx.addUniverse` in JavaScript) runs a periodic two-stage **Coarse $\to$ Fine** Point-in-Time funnel:

1. **Stage 1 (`CoarseAsset`):** filters liquid candidates by causal close price, rolling dollar volume, and filing availability (`has_fundamentals`).
2. **Stage 2 (`FineFundamental`):** filters survivors by `known_at_ns`-gated fundamental ratios (`roe`, `eps_growth_yoy`, `pe_ratio`, `market_cap_usd`, `dividend_yield`).

Inside `on_data`, `ctx.optimize_portfolio` (`ctx.optimizePortfolio` in JavaScript) solves cross-sectional weights over `data.active_universe` using `Optimizer.Hrp` (Hierarchical Risk Parity) and `Covariance.Denoised` (Marchenko-Pastur random-matrix shrinkage):

$$
\hat{\sigma}_i^{\text{shrunk}} = \sqrt{(1 - \delta)\hat{\sigma}_i^2 + \delta \sigma_0^2}, \qquad w_i^{\text{HRP}} \propto \left(\hat{\sigma}_i^{\text{shrunk}}\right)^{-1.35}
$$

[screened-hrp-universe.py](../../examples/unified-strategy-scripting/screened-hrp-universe.py)

Rebalancing monthly (`Resolution.Monthly`) across the 8-stock US large-cap universe after a 21-bar covariance warm-up, `ScreenedHrpUniverse` retains liquid names above \$100.00 with `roe >= 0.25` (25%) and `eps_growth_yoy >= 0.18` (18%), optimises a 42-bar denoised `HRP` allocation, and slices child orders via `Execution.Vwap`. Low monthly turnover keeps total execution friction to \$822 (2 bps/yr), compounding \$1,000,000.00 to \$1,485,538.07 (+48.6% total return, +21.19% `CAGR`) with a 2.24 annualized Sharpe (2.05 Smart Sharpe, 99.9% `PSR`) and 16.93% maximum drawdown.

> [!TIP]
> Gate cross-sectional optimization on `data.is_universe_rebalance_day` (`data.isUniverseRebalanceDay` in JavaScript) so daily price drift does not trigger unnecessary portfolio-wide turnover between scheduled monthly screens.
