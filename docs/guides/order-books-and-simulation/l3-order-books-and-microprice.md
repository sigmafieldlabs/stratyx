---
description: Inspect top-of-book depth imbalance and depth-weighted microprice inside custom Level-3 strategy callbacks, and enforce passive maker execution with post-only orders.
learn: microstructure/1.2
---

# Inspect L3 books, imbalance and microprice

The arithmetic midprice $m = \frac{1}{2}(p_b + p_a)$ treats a 10-lot bid against a 500-lot ask
identically to a balanced book. In empirical market microstructure, heavy resting depth on one side
pushes the conditional expected next trade price toward the thinner side—captured in real time by
**queue imbalance** and the **Stoikov microprice**.

## Queue imbalance and depth-weighted microprice

Given best bid $(p_b, q_b)$ and best ask $(p_a, q_a)$ with inside spread $s = p_a - p_b$, top-of-book
imbalance $I \in [-1, +1]$ and microprice $p_{\text{micro}}$ are defined by:

$$I = \frac{q_b - q_a}{q_b + q_a}, \qquad p_{\text{micro}} = \frac{p_b\,q_a + p_a\,q_b}{q_b + q_a} = m + \frac{s}{2}\,I$$

Notice the cross-weighting: when `bid_qty` exceeds `ask_qty` ($I > 0$), $p_{\text{micro}}$ weights
the ask price $p_a$ more heavily, shifting fair value above $m$ toward an imminent upward tick.
`Feed.replay_custom` (`replayCustom` in JavaScript, `replay_custom` in Rust) delivers every causal
top-of-book snapshot (`bid`, `ask`, `mid`, `microprice`, `imbalance`) to your strategy callback:

[microprice-vs-mid.py](../../examples/l3-order-books-and-microprice/microprice-vs-mid.py)

Across the `605` top-of-book updates in `datasets.l3_equity_feed()`, `43` snapshots exhibit strong
buy tilt ($I > 0.15$) and `325` exhibit sell tilt ($I < -0.15$). On the first buy-tilted snapshot—
\$185.04 $\times$ `171` lots against \$185.06 $\times$ `90` lots—imbalance reaches `+0.310`, pulling
microprice up to \$185.0531 versus the \$185.0500 arithmetic midprice.

## Guarantee passive liquidity provision with post-only

When a fast book shifts while your order is on the wire, an intended passive bid can arrive at or
above the new best ask and cross inadvertently as a fee-paying taker. Setting `post_only=True`
(`{ postOnly: true }` in JavaScript, `OrderFlags { post_only: true, .. }` in Rust) instructs the
matching engine to reject (or slide, when `post_only_slide` is enabled) any limit order that would
execute immediately on arrival:

[post-only-quoting.py](../../examples/l3-order-books-and-microprice/post-only-quoting.py)

Quoting passively only on the side aligned with microprice tilt achieves `100.0%` passive maker
execution across `2` fills (\$1.51 net P&L), while deliberately submitting `post_only` buy orders at
the opposing `bbo.ask` produces `0` fills because the exchange matching engine rejects every
marketable post-only arrival rather than charging taker fees.

> [!TIP]
> Enable `post_only_slide=True` (`{ postOnly: true, postOnlySlide: true }`) when you prefer the
> exchange to re-price a crossing order one tick inside the new touch instead of rejecting it.
