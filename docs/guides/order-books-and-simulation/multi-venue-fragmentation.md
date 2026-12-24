---
description: Audit execution quality across dark midpoint pools, inverted taker-maker exchanges and traditional lit venues using +1s markout scorecards.
learn: microstructure/1.1
---

# Simulate fragmented lit and dark venues

Modern equity and crypto liquidity fragments across venues with opposing fee structures and toxicity
profiles: **dark midpoint pools** (`IEX_DARK`), **inverted exchanges** (`EDGX_INV`, which pay a
rebate to *takers* or charge makers to attract queue-jumping liquidity), and **maker-taker lit
books** (`NASDAQ`, `BATS_LIT`). Smart Order Routers (`SOR`) rank venues not by raw fee rate alone,
but by **net `+1s` markout**.

## Decompose venue markouts across lit and dark pools

For each child fill of side $s \in \{+1, -1\}$ at price $p_{\text{fill}}$ when the consolidated
midprice is $m_0$ and the midprice one second later is $m_{+1\text{s}}$, Stratyx decomposes venue
execution quality (in basis points of notional) into three additive terms:

$$\underbrace{s\,\frac{m_0 - p_{\text{fill}}}{m_0}}_{\text{Spread Capture}} \;+\; \underbrace{s\,\frac{m_{+1\text{s}} - m_0}{m_0}}_{\text{Adverse Selection (+1s)}} \;+\; \underbrace{\frac{-\text{Fee}_{\text{cash}}}{q\,m_0}}_{\text{Net Rebate}} \;=\; \text{Net +1s Markout}$$

Evaluate the bundled 7-fill `AAPL` multi-venue blotter (`datasets.file("multi_venue_fills.csv")`)
through `Tca.from_fills_csv`:

[lit-vs-dark-routing.py](../../examples/multi-venue-fragmentation/lit-vs-dark-routing.py)

Inspecting the MiFID II RTS 27/28 venue scorecard reveals why headline fee schedules mislead naive
routers:

- **`IEX_DARK` (`26.4%` share, `+0.89` bps net `+1s`):** Midpoint pegging captures `+0.19` bps of
  spread improvement at fill time with `+0.75` bps of favorable `+1s` drift and minimal fee drag.
- **`EDGX_INV` (`27.9%` share, `+0.81` bps net `+1s`):** Gives up `-0.16` bps relative to mid but
  earns a positive rebate (`fee_cash < 0`) and `+0.82` bps `+1s` continuation.
- **`NASDAQ` (`30.7%` share, `+0.03` bps net `+1s`) vs `BATS_LIT` (`15.0%` share, `-0.89` bps net
  `+1s`):** Crossing the lit ask on `BATS_LIT` pays `-0.65` bps half-spread plus a lit taker fee
  with virtually zero post-fill price continuation (`+0.05` bps), signaling that resting lit supply
  had already repriced elsewhere.

## Compare lit-taker versus dark-and-inverted routing

Compare two `4,000`-share `AAPL` parent-order routing allocations across those four venues—a
**lit-taker-heavy SOR** (`3,000` shares swept across `NASDAQ` and `BATS_LIT`) versus a **dark +
inverted-first SOR** (`3,000` shares resting/pegged on `IEX_DARK` and `EDGX_INV`, sweeping only
`1,000` residual shares on lit books):

[inverted-venue-rebates.py](../../examples/multi-venue-fragmentation/inverted-venue-rebates.py)

Prioritizing dark midpoint price improvement and inverted-venue rebates cuts explicit exchange fees
from \$15.55 down to \$2.65 and slashes total Implementation Shortfall by more than two-thirds, from
`1.05` bps (\$77.35) to `0.33` bps (\$24.15).

> [!TIP]
> Feed live post-trade venue scorecards back into `SmartOrderRouter` routing weights so venues whose
> `net_markout_1s_bps` turns negative during toxic sweeps are automatically down-weighted.
