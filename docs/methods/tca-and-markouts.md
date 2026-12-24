# TCA and venue scorecards

## Perold (1988) 4-component Implementation Shortfall

Let $s \in \{+1, -1\}$ denote trade sign ($+1$ Buy, $-1$ Sell), $Q$ the target parent-order size,
$Q_{\text{exec}} \le Q$ the executed quantity ($Q_{\text{unfilled}} = Q - Q_{\text{exec}}$),
$P_{\text{dec}}$ the portfolio manager's decision price, $P_0$ the market arrival price when routing
begins, $\bar{P}_{\text{exec}}$ the quantity-weighted average execution price, $P_T$ the horizon
close price, and $F_{\text{cash}}$ net explicit commissions minus maker rebates.

Total **Paper Portfolio vs Real Portfolio Implementation Shortfall (`IS`)** in cash decomposes
identically into four additive components:

$$
\begin{aligned}
\text{IS}_{\text{cash}} &=
\underbrace{s\,Q_{\text{exec}}(P_0 - P_{\text{dec}})}_{\text{1. Delay / Latency Cost}}
+ \underbrace{s\,Q_{\text{exec}}(\bar{P}_{\text{exec}} - P_0)}_{\text{2. Trading / Market-Impact Cost}} \\
&\quad + \underbrace{F_{\text{cash}}}_{\text{3. Explicit Fees / Rebates}}
+ \underbrace{s\,Q_{\text{unfilled}}(P_T - P_{\text{dec}})}_{\text{4. Unfilled Opportunity Cost}}
\end{aligned}
$$

Normalized into basis points of decision notional $Q \cdot P_{\text{dec}}$:

$$
\text{IS}_{\text{bps}} = 10^4 \times \frac{\text{IS}_{\text{cash}}}{Q \cdot P_{\text{dec}}}
= \text{Delay}_{\text{bps}} + \text{Trading}_{\text{bps}} + \text{Fees}_{\text{bps}} + \text{Opportunity}_{\text{bps}}
$$

Positive basis points indicate execution cost; negative basis points indicate net price improvement
(for example, passive dark-midpoint fills or inverted-venue maker rebates exceeding adverse drift).

---

## Spread decomposition, post-fill markouts & `MiFID II` venue scorecards

For each child fill $i$ executed at price $P_i$ with trade sign $s_i \in \{+1, -1\}$, concurrent
reference midprice $M_{t_i}$, and post-trade midprice $M_{t_i + \Delta t}$ (e.g. $\Delta t = 1\text{s}$):

- **Effective half-spread (bps):**
  $$
  \text{EffSpread}_i = 10^4 \times \frac{s_i\,(P_i - M_{t_i})}{M_{t_i}}
  $$
  Negative effective half-spread means the fill captured spread passively (better than mid).
- **Adverse-selection markout / price impact at $+\Delta t$ (bps):**
  $$
  \text{Markout}_i(\Delta t) = 10^4 \times \frac{s_i\,(M_{t_i + \Delta t} - M_{t_i})}{M_{t_i}}
  $$
  For a passive maker fill, $\text{Markout}_i(\Delta t) < 0$ indicates **toxic flow** (the market
  continued moving through our resting quote immediately after filling us).
- **Realized spread capture (bps):**
  $\text{Realized}_i(\Delta t) = -\text{EffSpread}_i + \text{Markout}_i(\Delta t)$.

`Tca::from_fills_csv` aggregates these diagnostics by executing venue (`IEX_DARK`, `EDGX_INV`,
`NASDAQ`, `BATS_LIT`) into `VenueScorecard` tables reporting fill share, net fee/rebate bps, arrival
slippage, and `1s` toxicity markouts for `MiFID II` RTS 27/28 best-execution audits.
