---
description: Aggregate Level-3 trade executions under Time, Tick, Volume, Dollar, Imbalance and Run clocks to synchronize sampling with market information arrival.
learn: microstructure/4.4
---

# Resample trades across nine bar clocks

Chronological time bars oversample quiet midday lulls and undersample opening auctions or macro
news bursts, inducing heteroskedasticity and serial correlation in return series. `Feed.resample`
extracts trade prints from a Level-3 feed and aggregates them under any of Stratyx's nine streaming
`BarSpec` clocks (`Time`, `Tick`, `Volume`, `Dollar`, `TickImbalance`, `VolumeImbalance`,
`DollarImbalance`, `TickRun`, and `VolumeRun`).

## Activity clocks: Tick, Volume, and Dollar bars

Activity-driven clocks seal a bar whenever cumulative trade count, share/lot volume, or fixed-point
tick-lot notional reaches a constant threshold:

$$\sum_{i=1}^{m} 1 \ge \theta_{\text{tick}}, \qquad \sum_{i=1}^{m} v_i \ge \theta_{\text{vol}}, \qquad \sum_{i=1}^{m} p_{\text{ticks},i}\,v_i \ge \theta_{\text{dollar}}$$

In Python and JavaScript, pass a tagged dictionary or object matching Rust's `BarSpec` enum (such as
`{"Tick": {"trades_per_bar": 12}}` or `{"Dollar": {"tick_lots_per_bar": 35000000}}`). Returned bar
prices are exact integer `PriceTicks` (divide by `100.0` on `AAPL` to recover dollars):

[activity-clocks.py](../../examples/bar-clocks-and-resampling/activity-clocks.py)

Resampling the `AAPL` Level-3 session yields `12` bars under `Tick(12)` (first bar close \$185.05
on `1,961` lots), `11` bars under `Volume(2200)` (first bar close \$185.10 on `2,227` lots), and
`13` bars under `Dollar(35M)`, all converging to the terminal print at \$185.05.

## Information clocks: Imbalance and Run bars

Following López de Prado, **imbalance** and **run** clocks sample faster specifically when one-sided
informed order flow dominates the tape. Letting $b_i \in \{+1, -1\}$ denote aggressor trade sign and
$v_i$ lot volume, `VolumeImbalance` seals when net signed volume breaches $\theta_V$, while
`TickRun` seals when either buyer- or seller-initiated print counts reach $\theta_{\text{run}}$:

$$\left|\sum_{i=1}^{m} b_i\,v_i\right| \ge \theta_V, \qquad \max\!\left(\sum_{i : b_i = +1} 1,\; \sum_{i : b_i = -1} 1\right) \ge \theta_{\text{run}}$$

[imbalance-and-run-clocks.py](../../examples/bar-clocks-and-resampling/imbalance-and-run-clocks.py)

During aggressive institutional sweeps, `VolumeImbalance(250)` seals `22` bars averaging `6.5`
prints per bar (opening with `-276` net signed lots on an initial sell sweep), whereas `TickRun(3)`
seals `34` higher-frequency bars averaging `4.2` prints per bar.

> [!TIP]
> `Feed.resample` flushes any trailing partial bar at end-of-session so total resampled volume always
> equals 100% of executed tape volume. For streaming live aggregation without flushing incomplete
> bars, instantiate `BarAggregator::new(symbol, spec)` in Rust.
