---
description: Simulate asymmetric market-data and order-entry wire delays, reproduce in-flight CancelReject races, and protect resting passive quotes from toxic sweeps.
learn: microstructure/2.3
numbers: [15, 25, 20, 2.5, 4.0, 3.0]
---

# Model wire latency and cancel-reject races

Zero-latency backtests grant market makers an impossible superpower: canceling a resting bid at the
exact nanosecond an informed seller sweeps the level. On a real exchange wire, market data takes
$\Delta_{\text{md}}$ nanoseconds to reach your host, and your outbound cancel takes
$\Delta_{\text{entry}}$ nanoseconds to travel back to the matching engine.

## Anatomy of an in-flight CancelReject race

If an adverse book signal occurs at exchange time $t_{\text{sig}}$ and an aggressive sweep arrives
at $t_{\text{sweep}}$, your cancel loses the wire race whenever:

$$t_{\text{sig}} + \Delta_{\text{md}} + \Delta_{\text{entry}} > t_{\text{sweep}}$$

Under Stratyx's default co-located fiber profile (`LatencyProfile::colocated_micros`: `15` µs feed
propagation, `25` µs outbound entry, `20` µs ack return; compare `cloud_millis` at `2.5` ms /
`4.0` ms / `3.0` ms), the round-trip reaction loop spans roughly `40`+ µs plus deterministic jitter.
Compare an early warning signal at `1,040` µs (`50` µs before a `1,090` µs sell sweep) against a
late warning signal at `1,070` µs (`20` µs before the sweep):

[passive-quote-refresh.py](../../examples/latency-profiles-and-cancel-races/passive-quote-refresh.py)

- **Early cancel (`1,040` µs):** The strategy receives the \$185.02 ask step-down at `1,055` µs and
  its cancel reaches the matching engine around `1,080` µs—ahead of the `1,090` µs sweep (`0` fills,
  `0` cancel rejects, `+0.00` P&L).
- **Late cancel (`1,070` µs):** The cancel departs at `1,085` µs—while the order is still live—but
  arrives after the `1,090` µs sweep has already filled our \$185.00 bid (`1` adverse fill, `1`
  `CancelReject` race, and `-0.81` P&L after the book drops to \$184.92 / \$184.96).

> [!WARNING]
> An elevated `cancel_reject_races` count in `ReplayOutcome` is a direct diagnostic of toxic adverse
> selection: you are canceling *because* informed flow is already in flight toward your resting
> quote.

## Pre-emptive sweep protection on Level-3 feeds

Because reactive cancels cannot outrun a co-located sweep already on the wire, electronic market
makers pull or skew vulnerable quotes *pre-emptively* when top-of-book queue imbalance deteriorates,
before the touch completely depletes:

[sweep-protection.py](../../examples/latency-profiles-and-cancel-races/sweep-protection.py)

Refreshing quotes twice as frequently and withdrawing the bid whenever $I \le -0.10$ (and the ask
whenever $I \ge +0.10$) preserves `100.0%` passive maker execution while lifting net P&L on the
`AAPL` session from \$2.47 (`3` fills) to \$3.02 (`4` fills).
