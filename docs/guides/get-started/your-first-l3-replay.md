---
description: Replay an Avellaneda-Stoikov passive market maker over Level-3 Market-By-Order data, inspect spread and inventory metrics, and add pre-trade risk guards.
learn: microstructure/3.1
---

# Replay your first L3 strategy

Bar-level backtests assume passive limit orders fill whenever price touches a level. On a real
central limit order book (`CLOB`), a passive bid rests behind existing orders in a First-In,
First-Out (`FIFO`) queue and earns the spread only after every share ahead of it cancels or trades,
while risking adverse selection when an informed sweep clears the entire level.

`Feed.replay` runs strategies in closed loop against exact Level-3 Market-By-Order (`MBO`) `add`,
`cancel`, and `execute` messages, modeling wire latency, queue depletion, and maker rebates.

## Reservation price and optimal spread

The Avellaneda–Stoikov market maker shifts its symmetric quote center away from the midprice $s$
toward an inventory-adjusted reservation price $r(s, q, \tau)$ and posts an optimal full spread
$\delta^*$:

$$r(s, q, \tau) = s - q\,\gamma\,\sigma^2\,\tau, \qquad \delta^* = \gamma\,\sigma^2\,\tau + \frac{2}{\gamma}\ln\!\left(1 + \frac{\gamma}{\kappa}\right)$$

When net inventory $q > 0$ (long), $r < s$: both the bid and ask shift downward to discourage
additional buys and attract aggressive buyers to lift our ask. Here $\gamma$ is inventory risk
aversion (`risk_aversion_gamma`), $\sigma$ is diffusive volatility in ticks per $\sqrt{\text{s}}$,
$\tau$ is the horizon in seconds, and $\kappa$ measures exponential order-arrival decay away from
the touch.

## Replay a passive maker on AAPL

Load `datasets.l3_equity_feed()` (`606` intraday `AAPL` Level-3 events) and replay
`Strategy.avellaneda_stoikov` with $\gamma = 0.05$, `25`-lot quotes, a `250`-lot inventory ceiling,
and a `1`-tick hysteresis floor to prevent quote-flicker queue loss:

[passive-maker.py](../../examples/your-first-l3-replay/passive-maker.py)

Reading the replay metrics and 80-column blotter:

- **100.0% passive maker fills:** All `18` fills rest passively on the book (`post_only`), earning
  the venue's `-1.5` bps maker rebate rather than paying the `+2.5` bps taker fee.
- **Net mark-to-mid P&L (\$26.30):** Decomposed in the tearsheet into spread capture (`+1.88` bps),
  maker rebates, and mark-to-mid inventory drift on the ending `25`-lot position.

> [!TIP]
> Re-posting a passive order at the same price forfeits FIFO queue priority. Stratyx's built-in L3
> adapter cancels and replaces a resting side only when the target quote moves beyond
> `hysteresis_ticks`.

## Attach a synchronous pre-trade risk policy

In production under SEC Rule 15c3-5 and MiFID II RTS 6, pre-trade risk gates sit between strategy
logic and the outbound wire. Passing a `RiskPolicy` to `feed.replay` enforces maximum single-order
clip size (`max_order_lots`), worst-case net plus working position (`max_position_lots`), fat-finger
price collars (`price_collar_whole_bps`), cash drawdown limits, and Order-to-Trade Ratio (`OTR`)
throttles:

[risk-guarded-replay.py](../../examples/your-first-l3-replay/risk-guarded-replay.py)

With looser risk aversion ($\gamma = 0.02$) and `40`-lot desired clips, the unconstrained strategy
accumulates `40` lots of ending inventory and \$38.87 net P&L across `17` fills. Attaching a
`RiskPolicy` (`max_order_lots = 15`, `max_position_lots = 60`, \$25,000 drawdown cap) clamps every
outbound clip at the OMS boundary, cutting ending inventory exposure from `40` lots down to `15`
lots (\$14.58 net P&L).
