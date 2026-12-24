---
description: Drive Stratyx's zero-allocation L3SlabBook, MatchingEngine, ContingentOrderBook, OmsManager, AccountLedger and SmartOrderRouter directly in Rust.
learn: microstructure/5.3
---

# Drop beneath the front door in Rust

Tier-1 front doors (`Feed`, `Universe`, `OrderMandate`, `Tca`, `Runner`) orchestrate complete research and execution workflows across Python, JavaScript, and Rust. When building custom exchange simulators, colocation execution engines, or specialized clearing pipelines in Rust, you can drop directly into Stratyx's **Tier-2 building blocks** (`stratyx::book`, `stratyx::matching`, `stratyx::oms`, `stratyx::execution`) where every hot-path operation runs on fixed-point `PriceTicks(i64)` and `LotQty(i64)` with zero steady-state heap allocations.

## Mutate `L3SlabBook`, iceberg queues and contingent triggers

`L3SlabBook` pre-allocates a contiguous `Vec<L3OrderNode>` arena, an open-addressed Fibonacci-hashed `OrderId` table with backward-shift deletion (eliminating tombstone degradation), and a `3`-level hierarchical `16 × 64 × 64` occupancy bitmap (`Bitmap65536`) that resolves Best Bid and Best Ask in $O(1)$ time via three hardware bit-scan (`leading_zeros` / `trailing_zeros`) instructions.

Pairing `L3SlabBook` with `MatchingEngine` and `ContingentOrderBook` gives you full exchange matching semantics—including `PostOnly` price-sliding (`post_only_slide`), hidden iceberg peak replenishment, Self-Trade Prevention (`STP`), and ratcheting `TrailingStop` / `StopLimit` / `MarketIfTouched` order election:

[slab-book-and-matching.rs](../../examples/beneath-the-front-door/slab-book-and-matching.rs)

Walking through the three deterministic transitions:

1. **`PostOnly` price-to-comply slide:** A resting `120`-lot sell iceberg at `18,502` (`$185.02`) exposes only its `40`-lot display peak (`vis_ask = 40`). When an incoming `30`-lot `PostOnly` buy arrives priced aggressively at `18,505` with `post_only_slide: true`, `MatchingEngine` slides it passively to `18,501` (`1` tick inside the `18,502` ask) instead of rejecting or crossing.
2. **Iceberg hidden-reserve replenishment:** An aggressive `60`-lot `IOC` buy at `18,502` sweeps the `40`-lot visible peak and immediately draws `20` additional lots from the `80`-lot hidden reserve (`2` `MatchFill` events, `60` total filled lots), leaving a replenished `20`-lot visible ask resting at the tail of the `18,502` level.
3. **Ratcheting `TrailingStop` election:** Anchored at `18,502` with a `15`-tick trailing offset, the `25`-lot sell stop starts at `18,487`. A rally to `18,516` ratchets the high-water mark upward and lifts the effective stop to `18,501` (`0` elections during the rally); the subsequent pullback to `18,501` elects the order immediately and sweeps `25` lots against resting bid liquidity.

## Reconcile `OmsManager`, lot-accounting ledgers and hybrid `SOR`

Above the order book, `OmsManager` tracks order lifecycles and `OneCancelsOther` (`OCO`) bracket links, `AccountLedger` enforces exact cash/realized/unrealized P&L conservation across tax-lot accounting rules (`Fifo`, `Lifo`, `AverageCost`), and `SmartOrderRouter` + `CarteaJaimungalPegger` split child slices across Dark Midpoint, Inverted Taker-Rebate, and Lit Maker-Taker venues.

For a buy child slice on venue $v$ quoting executable price $P_v$ with taker fee rate $f_v$ and dark adverse-selection markout penalty $\tau_v$, `SmartOrderRouter::route_hybrid` ranks venues by all-in effective price:

$$
P_{v,\text{eff}}^{\text{buy}} = P_v\,\big(1 + f_v + \tau_v\,\mathbb{I}_{\text{dark}}(v)\big)
$$

while enforcing dark allocation caps and Minimum Acceptable Quantity (`MAQ`) anti-gaming floors.

[oms-ledger-and-sor.rs](../../examples/beneath-the-front-door/oms-ledger-and-sor.rs)

Inspecting the three subsystems:

- **`OmsManager` `OCO` linkage:** Filling `25` lots on `ClientOrderId(102)` automatically returns `[ClientOrderId(101)]` so the execution loop immediately cancels the peer take-profit/stop leg.
- **`AccountLedger` conservation identity:** Buying `10` shares at `$180.00` and `10` shares at `$190.00`, then selling `10` shares at `$196.00` (`$1.00` fee per fill, `$196.00` mark) shifts the split between realized and unrealized P&L across `FIFO` (`$160.00` realized, `$60.00` unrealized), `LIFO` (`$60.00` realized, `$160.00` unrealized), and `AverageCost` (`$110.00` realized, `$110.00` unrealized)—while total account equity remains invariant at `$100,217.00` (`$100,000 + $220 - $3` fees) under every lot method.
- **Tactical pegging & hybrid `SOR`:** With a `4`-tick NBBO spread (`18,500` $\times$ `18,504`) and zero schedule lag, `CarteaJaimungalPegger` selects `DarkMidpointPeg`. For an aggressive `200`-lot sweep, `SmartOrderRouter::route_hybrid` first takes all `120` lots on inverted venue `2` (`18,504` raw ticks minus `-1.5` bps taker rebate = `18,501.22` effective ticks, `MAQ = 0`), then routes the remaining `80` lots to dark midpoint venue `10` (`18,502` raw ticks plus `+1.0` bps fee and `+1.0` bps toxicity penalty = `18,505.70` effective ticks) with a `25%` `MAQ` floor of `20` lots to block `1`-lot pinging sharks.

> [!NOTE]
> This chapter covers native Rust zero-allocation Tier-2 primitives (`stratyx::book`, `stratyx::oms`, `stratyx::execution`) and live OEMS traits that power the cross-language engine under the hood.
