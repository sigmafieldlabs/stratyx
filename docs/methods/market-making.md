# Electronic market making

## Avellaneda–Stoikov (2008) inventory market making

A CARA market maker with risk aversion $\gamma_{\text{MM}} > 0$, signed inventory $q_t$, midprice
or microprice $S_t$ with tick diffusivity $\sigma$, terminal horizon $T - t$, and exponential fill
arrival intensity $\Lambda(\delta) = A e^{-\kappa_{\text{MM}} \delta}$ quotes around the
inventory-skewed **reservation price**:

$$
r(S_t, q_t, t) = S_t - q_t\,\gamma_{\text{MM}}\,\sigma^2\,(T - t)
$$

with optimal total quoted spread:

$$
\delta^b + \delta^a = \gamma_{\text{MM}}\,\sigma^2\,(T - t) + \frac{2}{\gamma_{\text{MM}}}\ln\!\left(1 + \frac{\gamma_{\text{MM}}}{\kappa_{\text{MM}}}\right)
$$

centering passive quotes at $P_t^{\text{bid}} = \lfloor r - \frac{1}{2}(\delta^b + \delta^a) \rfloor$
and $P_t^{\text{ask}} = \lceil r + \frac{1}{2}(\delta^b + \delta^a) \rceil$, clamped so quotes never
cross the opposite touch when `Post-Only` is active.

### Quote-flicker hysteresis

Because cancelling and replacing a resting limit order forfeits `FIFO` queue priority and burns
Order-to-Trade Ratio (`OTR`) budget, `apply_quote_hysteresis` suppresses cancel-replace updates
whenever both new bid and ask ticks lie within `hysteresis_ticks` of the currently working orders.

---

## Guéant–Lehalle–Fernandez-Tapia (`GLFT`, 2013) infinite-horizon quoting

On 24/7 crypto perpetuals and continuous FX ECNs, there is no natural session close $T$. `GLFT`
solves the stationary infinite-horizon HJB equation subject to hard inventory walls
$q_t \in [-Q_{\max}, +Q_{\max}]$:

$$
\delta_{\infty}^b(q) = \frac{1}{\kappa_{\text{MM}}}\ln\!\left(1 + \frac{\gamma_{\text{MM}}}{\kappa_{\text{MM}}}\right)
+ \frac{2q + 1}{2}\sqrt{\frac{\sigma^2 \gamma_{\text{MM}}}{2 A \kappa_{\text{MM}}}\left(1 + \frac{\gamma_{\text{MM}}}{\kappa_{\text{MM}}}\right)^{1 + \kappa_{\text{MM}}/\gamma_{\text{MM}}}}
$$

$$
\delta_{\infty}^a(q) = \frac{1}{\kappa_{\text{MM}}}\ln\!\left(1 + \frac{\gamma_{\text{MM}}}{\kappa_{\text{MM}}}\right)
- \frac{2q - 1}{2}\sqrt{\frac{\sigma^2 \gamma_{\text{MM}}}{2 A \kappa_{\text{MM}}}\left(1 + \frac{\gamma_{\text{MM}}}{\kappa_{\text{MM}}}\right)^{1 + \kappa_{\text{MM}}/\gamma_{\text{MM}}}}
$$

At $q = +Q_{\max}$ the bid leg is automatically disabled (`en_bid = false`, reduce-only ask
quoting); at $q = -Q_{\max}$ the ask leg is disabled (`en_ask = false`), bounding worst-case
inventory deterministically without arbitrary terminal-horizon decay.
