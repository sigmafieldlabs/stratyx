---
description: Parse multi-venue fill blotters with Tca.from_fills_csv, inspect MiFID II venue scorecards and +1s markouts, and isolate toxic dark or inverted-fee fills.
learn: microstructure/2.1
numbers: [27, 28]
---

# Audit venue scorecards and markout toxicity

A cheap fill price at execution timestamp $t$ is not necessarily a good fill. On fragmented equity and ECN markets, maker-taker fee schedules and dark-pool midpoint pegs attract different counterparty mixtures: an inverted-fee venue pays a taker rebate to cross, which often draws latency-sensitive arbitrageurs picking off stale resting quotes milliseconds before the consolidated mid-price jumps.

`Tca.from_fills_csv` (`Tca.fromFillsCsv` in JavaScript, `Tca::from_fills_csv` in Rust) ingests a post-trade fill ledger and builds both the Perold waterfall and a MiFID II RTS 27/28 venue execution scorecard ranked by net `+1s` markout.

## Decompose venue markouts into spread, toxicity and rebate

For each fill $i$ of side sign $s \in \{+1, -1\}$, quantity $q_i$, fill price $P_i$, simultaneous midpoint $M_i$, post-fill `+1s` midpoint $M_{i,+1\text{s}}$, and explicit fee $f_i$ (where $f_i < 0$ is a rebate), Stratyx decomposes net `+1s` execution quality per venue in basis points:

$$
\begin{aligned}
\text{Spread Capture}_{\text{bps}} &= s \, \frac{M_i - P_i}{M_i} \times 10{,}000 \\
\text{Adverse Selection}_{+1\text{s, bps}} &= s \, \frac{M_{i,+1\text{s}} - M_i}{M_i} \times 10{,}000 \\
\text{Net Rebate}_{\text{bps}} &= \frac{-f_i}{q_i P_i} \times 10{,}000 \\
\text{Net Markout}_{+1\text{s, bps}} &= \text{Spread Capture} + \text{Adverse Selection}_{+1\text{s}} + \text{Net Rebate}
\end{aligned}
$$

Positive `+1s` adverse selection means the market moved *in favour* of our trade over the second after execution (clean momentum or well-timed liquidity capture); negative `+1s` adverse selection means the market reversed against us immediately after we were filled (toxic flow).

[multi-venue-scorecard.py](../../examples/venue-scorecards-and-markouts/multi-venue-scorecard.py)

Across the bundled 7-fill `multi_venue_fills.csv` blotter (`VWAP` \$185.0337, total shortfall +0.85 bps or \$109.70), `IEX_DARK` leads the routing table with +0.89 bps net `+1s` markout (`26.4%` volume share, +0.19 bps midpoint spread capture, +0.75 bps favourable `+1s` drift, and -0.05 bps dark fee). `EDGX_INV` follows closely at +0.81 bps (`27.9%` share) thanks to its +0.15 bps inverted rebate, whereas `BATS_LIT` (`15.0%` share) trails at -0.89 bps after paying -0.65 bps of spread and -0.30 bps of taker fee with only +0.05 bps post-fill follow-through.

## Flag toxic venues for smart order router re-weighting

Smart Order Routers (`SOR`) periodically audit venue toxicity to demote venues where nominal rebates mask post-fill reversion. Below we construct a four-venue `AAPL` buy blotter where `EDGX_INV` and `BATS_LIT` experience sharp post-fill midpoint drops (`$185.010` to `$184.960` and `$185.020` to `$184.965`).

[toxic-sweep-diagnosis.py](../../examples/venue-scorecards-and-markouts/toxic-sweep-diagnosis.py)

Even though `EDGX_INV` executes right at the midpoint (0.00 bps spread cost) and pays a +0.15 bps rebate, its -2.70 bps `+1s` adverse selection pulls net `+1s` markout down to -2.55 bps (`TOXIC`). `BATS_LIT` combines -1.08 bps of spread crossing with -2.97 bps of adverse reversion and -0.22 bps of fees for -4.27 bps net markout (`TOXIC`), whereas `IEX_DARK` (+1.14 bps) and `NASDAQ` (+0.16 bps) remain `CLEAN`.

> [!TIP]
> Never rank execution venues by explicit fee or rebate tier alone. A +0.15 bps inverted rebate that carries -2.70 bps of `+1s` adverse selection finishes at -2.55 bps net markout, trailing a -0.05 bps dark midpoint venue whose +0.92 bps follow-through delivers +1.14 bps net markout.
