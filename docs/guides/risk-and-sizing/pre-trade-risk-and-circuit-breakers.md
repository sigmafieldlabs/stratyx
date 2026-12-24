---
description: Bound single-clip size, worst-case inventory, fat-finger price collars and drawdown circuit breakers with RiskPolicy on L3 replays and RiskLimits on unified scripts.
learn: microstructure/5.3
---

# Enforce pre-trade risk limits and collars

In production electronic trading, risk management cannot wait for an end-of-day report. Regulatory market-access rules (`SEC Rule 15c3-5` and `MiFID II RTS 6 / RTS 9`) mandate synchronous, non-bypassable pre-trade checks on every outbound order before a packet touches the exchange wire. Stratyx enforces these limits identically across Level-3 microstructure replays (`RiskPolicy`) and multi-asset `Runner.backtest` strategy scripts (`RiskLimits`).

## Pre-trade exposure and collar invariants

Before admitting an order of side $s \in \{+1, -1\}$, quantity $\Delta q > 0$, and limit price $p_{\text{lim}}$ against reference midprice $p_{\text{ref}}$, the engine verifies:

1. **Single-order clip cap:** $\Delta q \le Q_{\text{clip}}$.
2. **Worst-case open plus settled inventory bound:** Accounting for working buy orders $q^{\text{open,buy}}_t \ge 0$ and working sell orders $q^{\text{open,sell}}_t \ge 0$ already resting on the book,
   $$
   \big|q_t + q^{\text{open,buy}}_t + \Delta q\big| \le Q_{\max} \quad (\text{Buy}),
   \qquad
   \big|q_t - q^{\text{open,sell}}_t - \Delta q\big| \le Q_{\max} \quad (\text{Sell})
   $$
3. **Fat-finger price collar:** Aggressive crossing distance from mid cannot exceed $\kappa_{\text{bps}}$ basis points:
   $$
   s \cdot \frac{p_{\text{lim}} - p_{\text{ref}}}{p_{\text{ref}}} \le \kappa_{\text{bps}} \times 10^{-4}
   $$
4. **Intraday drawdown & `MiFID II` Order-to-Trade Ratio (`OTR`):** Peak-to-trough cash drawdown must remain below $D_{\max}$, and Laplace-smoothed message intensity $(\text{orders}) / (\text{fills} + 1)$ cannot exceed $\text{OTR}_{\max}$ after the initial grace allowance.

## Cap passive inventory in Level-3 replay

Attach `RiskPolicy` to `Feed.replay` to compare a loose institutional ceiling against a tight desk cap on an Avellaneda–Stoikov market maker requesting `40`-lot quotes and a `200`-lot strategy ceiling.

[tight-vs-loose-inventory-caps.py](../../examples/pre-trade-risk-and-circuit-breakers/tight-vs-loose-inventory-caps.py)

Under the **Loose Policy** (`max_order_lots = 100`, `max_position_lots = 250`, `150`-bps collar, `$50,000` drawdown stop, `20.0` max `OTR`), the strategy's native `40`-lot quote size is unclipped, accumulating `+40` lots of peak and terminal inventory for `+$41.50` net P&L across `20` passive maker fills (`100.0%` maker ratio). Switching to the **Tight Policy** (`max_order_lots = 15`, `max_position_lots = 30`, `100`-bps collar, `$10,000` drawdown stop, `15.0` max `OTR`) clips outbound child slices to `15` lots and halts same-side quoting once inventory approaches the cap—cutting peak inventory from `40` lots to `15` lots and scaling net P&L proportionally to `+$15.56` without modifying a line of strategy logic.

> [!TIP]
> Keep `RiskPolicy` separate from `StrategySpec` in configuration files so the risk desk can tighten `max_order_lots` or `max_position_lots` during macro announcements without touching validated alpha parameters.

## Bound portfolio concentration in unified scripts

When authoring cross-asset or single-name scripts via `Strategy` (`StrategyScript` in Rust) and `Runner.backtest`, pass `RiskLimits` to `ctx.set_risk_limits(...)` inside `initialize` to enforce maximum portfolio weight (`max_position_pct`), lot ceilings (`max_order_lots`, `max_position_lots`), peak-to-trough percentage circuit breakers (`max_drawdown_pct`), and `price_collar_bps`.

[script-risk-limits.py](../../examples/pre-trade-risk-and-circuit-breakers/script-risk-limits.py)

In both runs, `on_data` requests a `90%` (`0.90`) portfolio allocation to `NVDA` via Almgren–Chriss slicing whenever the `8`-day `EMA` leads the `21`-day `EMA`:

- **Unconstrained (`max_position_pct = 1.00`):** Admits the full `90%` target, growing `$200,000` initial cash to `$254,589.38` (`+27.29%` return, `2.52` Sharpe) while sustaining a `6.10%` peak-to-trough drawdown.
- **Capped (`max_position_pct = 0.25`, `max_order_lots = 150`, `max_position_lots = 600`):** Clamps single-name concentration at `25%` (`0.25`) of mark-to-market equity, reducing max drawdown by more than two-thirds to `1.71%` (`$213,999.43` final equity, `+7.00%` return, `1.19` Sharpe).
