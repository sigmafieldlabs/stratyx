---
description: Compare TWAP, U-shape VWAP, Almgren-Chriss and Obizhaeva-Wang execution schedules on a 50,000-share mandate and audit post-trade Implementation Shortfall.
learn: microstructure/2.1
---

# Schedule an order and audit TCA

Executing an institutional parent order requires trading off **market impact** (slicing too fast
pushes price against you) against **timing risk** (slicing too slowly exposes unexecuted shares to
adverse price drift). Stratyx pairs pre-trade trajectory optimization (`feed.compare_execution`)
with post-trade Transaction Cost Analysis (`Tca`).

## Pre-trade cost versus timing-risk frontier

Under Almgren & Chriss, slicing a parent quantity $X$ into discrete child trades $n_1, \dots, n_N$
over horizon $T$ with slice width $\Delta t = T / N$ minimizes expected Implementation Shortfall
plus $\lambda$-weighted variance:

$$\min_{\{x_k\}} \; \underbrace{\frac{1}{2}\gamma X^2 + \eta \sum_{k=1}^{N} \frac{n_k^2}{\Delta t}}_{\mathbb{E}[\text{IS}]} \;+\; \lambda \underbrace{\sigma^2 \Delta t \sum_{k=1}^{N} x_k^2}_{\operatorname{Var}[\text{IS}]}$$

where $x_k$ is remaining inventory after slice $k$, $\eta$ is temporary linear impact, $\gamma$ is
permanent impact, and $\sigma$ is arithmetic volatility per minute. Compare `TWAP`, intraday
U-shaped `VWAP`, `AlmgrenChriss` ($\lambda = 0.0001$), and transient-resilience `ObizhaevaWang`
($\rho = 0.15$) on `datasets.execution_mandate()` (`50,000` shares of `AAPL` at \$185.00 over `30`
minutes in `10` slices):

[execution-frontier.py](../../examples/your-first-execution-and-tca/execution-frontier.py)

The efficient frontier exposes the fundamental agency trade-off:

- **`TWAP` (`7.66` bps expected IS, `22.13` bps timing std):** Minimizes temporary impact by
  spreading volume uniformly (`10.0%` per slice), leaving maximum inventory exposed to volatility.
- **`VWAP (U=1.2)` (`7.80` bps IS, `21.47` bps std) & `Obizhaeva-Wang (ρ=0.15)` (`8.51` bps IS,
  `20.88` bps std):** Concentrate liquidity demand at session boundaries where book depth and
  resilience replenish.
- **`Almgren-Chriss (λ=1e-4)` (`14.35` bps IS, `6.27` bps std):** Front-loads execution to slash
  timing-risk standard deviation by more than two-thirds in exchange for `6.69` bps of extra impact
  (`14.35 - 7.66`, reflected in the schedule's steep initial trajectory).

## Audit post-trade Perold shortfall and venue markouts

Once child orders fill across fragmented venues, `Tca` decomposes realized slippage relative to the
decision price $P_{\text{dec}}$ into Perold's four additive components—Delay, Market Impact,
Explicit Fees/Rebates, and Unfilled Opportunity Cost—and scores each venue on `+1s` post-fill
adverse selection:

$$\text{IS}_{\text{cash}} = \underbrace{Q_{\text{exec}}(P_{\text{arr}} - P_{\text{dec}})}_{\text{Delay}} + \underbrace{Q_{\text{exec}}(\bar{P}_{\text{fill}} - P_{\text{arr}})}_{\text{Impact}} + \text{Fees} + \underbrace{(Q_{\text{target}} - Q_{\text{exec}})(P_{\text{close}} - P_{\text{dec}})}_{\text{Opportunity}}$$

[post-trade-tca.py](../../examples/your-first-execution-and-tca/post-trade-tca.py)

Across the `7,500`-share target (`7,000` shares filled across `7` child executions), total shortfall
is `2.02` bps (\$279.70 = \$140.00 delay + \$95.70 impact + \$14.00 net fees + \$30.00 unfilled
opportunity). On the MiFID II venue scorecard, dark midpoint fills on `IEX_DARK` (`+0.89` bps net
`+1s` markout) and inverted maker rebates on `EDGX_INV` (`+0.15` bps rebate, `+0.81` bps net `+1s`)
outperform lit taker sweeps on `BATS_LIT` (`-0.30` bps fee, `-0.89` bps net `+1s`).

> [!NOTE]
> In Stratyx TCA scorecards, positive `Spread`, `Rebate`, and `Net +1s` bps values represent cost
> savings (price improvement or net rebates earned) for the order, whereas negative values represent
> trading costs or toxic post-fill adverse selection.
