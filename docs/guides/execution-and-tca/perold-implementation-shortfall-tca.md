---
description: Attribute post-trade execution slippage into Perold delay cost, market impact, explicit fees and unfilled opportunity cost across complete and partial fills.
learn: microstructure/2.1
numbers: [1988]
---

# Decompose Perold implementation shortfall

Comparing average fill price against intraday `VWAP` hides two major sources of execution drag: price drift between the portfolio manager's signal timestamp and order release to the market, and alpha missed when passive limit orders fail to fill before price runs away. Perold (1988) defines **Implementation Shortfall (`IS`)** as the exact cash difference between a frictionless paper portfolio marked at decision price $P_d$ and the realised live portfolio.

## Attribute the four telescoping shortfall components

For an order of side sign $s \in \{+1, -1\}$ (+1 for `Buy`, -1 for `Sell`), target quantity $Q$, executed quantity $Q_{\text{exec}} \le Q$, decision price $P_d$, desk arrival mid-price $P_0$, volume-weighted average fill price $\bar{P}_{\text{exec}}$, horizon close price $P_{\text{end}}$, and net explicit fees $F_{\text{cash}}$, `Tca.evaluate` (`ImplementationShortfallBreakdown::compute` in Rust) computes four exact telescoping cash terms:

$$
\begin{aligned}
\text{Delay Cost} &= s \, Q_{\text{exec}} (P_0 - P_d) \\
\text{Execution Impact} &= s \, Q_{\text{exec}} (\bar{P}_{\text{exec}} - P_0) \\
\text{Opportunity Cost} &= s \, (Q - Q_{\text{exec}}) (P_{\text{end}} - P_d) \\
\text{Total Shortfall} &= \text{Delay Cost} + \text{Execution Impact} + \text{Opportunity Cost} + F_{\text{cash}}
\end{aligned}
$$

Normalising by decision notional $Q \cdot P_d$ expresses total shortfall in basis points:

$$
\text{IS}_{\text{bps}} = \frac{\text{Total Shortfall}}{Q \cdot P_d} \times 10{,}000
$$

[four-part-shortfall.py](../../examples/perold-implementation-shortfall-tca/four-part-shortfall.py)

On a fully filled 10,000-share buy order where price drifts from $P_d = \$185.00$ to $P_0 = \$185.06$ before release and fills at $\bar{P}_{\text{exec}} = \$185.19$ with \$125.00 in explicit fees, delay accounts for \$600.00, market impact and spread crossing account for \$1,300.00, explicit fees add \$125.00, and opportunity cost is \$0.00. Total shortfall sums identically to \$2,025.00, or 10.95 bps of the \$1,850,000 decision notional.

> [!NOTE]
> Positive cash and basis-point numbers in Stratyx `TCA` always represent **cost** (slippage or fees paid by the trader), while negative numbers represent **price improvement or net maker rebates** earned relative to the benchmark.

## Diagnose passive limit-order opportunity cost

Evaluating an algorithm solely on filled shares creates a classic principal-agent distortion: an overly passive peg can post negative execution impact and earn maker rebates by filling only when price moves against the signal, leaving the order incomplete when alpha realises.

[unfilled-opportunity-cost.py](../../examples/perold-implementation-shortfall-tca/unfilled-opportunity-cost.py)

When `AAPL` rallies from decision price \$185.00 (arrival \$185.04) to a horizon close of \$185.80, the `Full Fill` execution pays \$1,600.00 in market impact and \$140.00 in taker fees for an all-in shortfall of 11.57 bps. The `Passive 60%` execution fills 6,000 shares at \$185.03—capturing -\$60.00 of spread improvement relative to arrival plus a -\$36.00 maker rebate—but leaves 4,000 shares unexecuted. Perold's \$3,200.00 opportunity cost exposes the true economic drag: total shortfall jumps to 18.08 bps—far worse than the 11.57 bps cost of crossing the spread and completing the trade.
