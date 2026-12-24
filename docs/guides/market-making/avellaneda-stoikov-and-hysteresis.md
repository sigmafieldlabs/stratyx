---
description: Tune Avellaneda-Stoikov inventory risk aversion and quote-flicker hysteresis on Level-3 order books to balance turnover, ending inventory and FIFO queue priority.
learn: microstructure/3.1
---

# Quote with Avellaneda-Stoikov and hysteresis

Passive market makers face two competing microstructure forces: **inventory risk** (holding a
directional position when midprice trends) and **queue priority loss** (canceling and re-posting a
limit order on tiny sub-tick reservation shifts, forfeiting the front of the FIFO queue and inflating
MiFID II Order-to-Trade Ratios).

## Inventory risk aversion and spread-skew coupling

In Avellaneda & Stoikov's Hamilton–Jacobi–Bellman solution over horizon $\tau$ with diffusive
volatility $\sigma$ and exponential fill-intensity decay $\kappa$, the risk-aversion parameter
$\gamma$ simultaneously governs inventory skew and base spread width:

$$r(s, q, \tau) = s - q\,\gamma\,\sigma^2\,\tau, \qquad \delta^*(\gamma) = \gamma\,\sigma^2\,\tau + \frac{2}{\gamma}\ln\!\left(1 + \frac{\gamma}{\kappa}\right)$$

Sweep `risk_aversion_gamma` across `0.01`, `0.05`, and `0.12` on `datasets.l3_equity_feed()` (`25`
quote lots, `250` max inventory lots, `1`-tick hysteresis):

[inventory-risk-aversion.py](../../examples/avellaneda-stoikov-and-hysteresis/inventory-risk-aversion.py)

- **Low risk aversion (`gamma = 0.01`):** Posts tight quotes around mid, capturing `25` passive
  maker fills (`100.0%` maker share) and \$31.10 net P&L while carrying `25` lots of ending
  inventory.
- **Balanced risk aversion (`gamma = 0.05`):** Skews quotes away from accumulated inventory after
  each fill, executing `18` passive fills for \$26.30 net P&L (`+1.88` bps spread capture).
- **High risk aversion (`gamma = 0.12`):** Widens the reservation spread into deeper book levels and
  skews aggressively to flatten inventory back to `0` ending lots across `2` completed fills (\$4.39
  net P&L).

## Suppress quote flicker with hysteresis bands

When midprice or inventory jitters by a fraction of a tick, naive quoters cancel and replace active
orders repeatedly. Stratyx's hysteresis filter retains a working bid/ask pair $(b_{\text{prev}},
a_{\text{prev}})$ unless the new target quote $(b_{\text{raw}}, a_{\text{raw}})$ shifts by at least
$h = \text{hysteresis\_ticks}$:

$$b_{\text{next}} = \begin{cases} b_{\text{raw}} & \text{if } |b_{\text{raw}} - b_{\text{prev}}| \ge h \\ b_{\text{prev}} & \text{otherwise} \end{cases}$$

[quote-hysteresis.py](../../examples/avellaneda-stoikov-and-hysteresis/quote-hysteresis.py)

Raising `hysteresis_ticks` from `1` tick to `2` ticks (`volatility_ticks = 1.2`) cuts total
`orders_submitted` from `68` down to `49` (`48` at `4` ticks) while preserving all `23` passive
maker fills and \$28.71 net P&L (versus \$29.46 at `1` tick)—dramatically lowering exchange message
load and MiFID II RTS 9 `OTR` consumption without sacrificing queue fills.

> [!TIP]
> Set `hysteresis_ticks >= 2` on noisy small-tick instruments where microprice oscillates by one
> tick every few milliseconds without depleting top-of-book depth.
