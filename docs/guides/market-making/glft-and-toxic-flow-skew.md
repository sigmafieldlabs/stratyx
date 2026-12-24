---
description: Deploy infinite-horizon Guéant-Lehalle-Fernandez-Tapia (GLFT) market making with hard inventory caps on 24/7 crypto perpetuals and spot FX ECNs.
learn: microstructure/3.2
numbers: [0.1, 0.00001]
---

# Run GLFT quoting on crypto perps and FX

Avellaneda–Stoikov requires choosing an artificial terminal horizon $\tau$—natural near a 16:00
equity closing auction, but awkward on 24/7 crypto perpetual futures (`BTCUSDT`) and continuous
global spot FX ECNs (`EURUSD`). Guéant, Lehalle, and Fernandez-Tapia (`GLFT`) solve the stationary
infinite-horizon HJB problem under a **hard inventory ceiling** $|q| \le Q_{\max}$.

## Stationary GLFT quotes and boundary pullbacks

Letting $A e^{-\kappa \delta}$ denote passive fill arrival intensity at distance $\delta$ ticks from
midprice, the asymptotic GLFT bid and ask half-spreads $\delta^b_\infty(q)$ and $\delta^a_\infty(q)$
are time-invariant functions of current inventory $q$:

$$\delta_{\infty}^b(q) = c_1 + \frac{\Delta}{2}(2q + 1), \qquad \delta_{\infty}^a(q) = c_1 - \frac{\Delta}{2}(2q - 1)$$

$$c_1 = \frac{1}{\kappa}\ln\!\left(1 + \frac{\kappa}{\gamma}\right), \qquad \Delta = \sqrt{\frac{\gamma\,\sigma^2}{2 A \kappa}\left(1 + \frac{\kappa}{\gamma}\right)^{1 + \kappa/\gamma}}$$

Whenever $q \ge Q_{\max}$, `GlftQuoteEngine` disables the bid entirely (quoting ask-only to
mean-revert inventory); whenever $q \le -Q_{\max}$, it disables the ask. Replay `Strategy.glft` on
`datasets.l3_crypto_perp_feed()` (`261` `BTCUSDT` Level-3 events at `10.0` ticks per dollar):

[glft-crypto-perp.py](../../examples/glft-and-toxic-flow-skew/glft-crypto-perp.py)

With $\gamma = 0.6$, $\sigma = 0.8$ ticks/$\sqrt{\text{s}}$, $A = 2.0$, $\kappa = 1.2$, `15`-lot
clips, and a hard `60`-lot inventory ceiling, the `BTCUSDT` quoter executes `14` fills at `100.0%`
passive maker share, ending with `-15` lots and \$2,081.67 net P&L (combining `+0.06` bps spread
capture and `-1.5` bps maker rebates on high-notional `BTCUSDT` contracts).

## Skew spot FX quotes against toxic ECN queue imbalance

Institutional spot FX ECNs (`datasets.l3_fx_spot_feed()`, `EURUSD` at `0.1`-pip \$0.00001 ticks,
`price_scale = 100,000`) exhibit sub-pip spreads where top-of-book queue imbalance $I$ warns of
imminent dealer sweeps. Combine baseline `Strategy.glft` on `EURUSD` with a custom `replay_custom`
maker that backs its passive quote away by `1` fractional pip whenever opposing queue imbalance
exceeds `0.10`:

[fx-imbalance-skew.py](../../examples/glft-and-toxic-flow-skew/fx-imbalance-skew.py)

Stationary `Strategy.glft` ($\gamma = 0.8$, $\sigma = 0.5$, $A = 2.5$, $\kappa = 1.5$) captures `11`
passive fills (`+0.0426` net P&L per unit lot scale, `20` ending lots), while the conservative
imbalance-skewed custom quoter steps back `1` tick during one-sided bursts to finish completely flat
(`0` ending lots across `2` paired round-trip fills, `+0.0069` net P&L).

> [!NOTE]
> When authoring custom FX or sub-penny strategies in `replay_custom`, compute tick offsets on
> integer `bbo.bid_ticks` / `bbo.bidTicks` (`bbo.bid.price` in Rust) before dividing by
> `price_scale` so quote prices never drift off the venue's discrete tick ladder.
