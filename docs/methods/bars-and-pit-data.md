# Bar clocks and point-in-time data

## Nine information and activity bar clocks (`BarSpec`)

Chronological time bars oversample quiet midday lulls and undersample opening, macro-release, and
closing bursts. `BarAggregator` and `Feed::resample` seal `OHLCV` bars in $O(1)$ streaming time per
trade print $(t_i, P_i, v_i, \epsilon_i)$ across nine sampling clocks, where
$\epsilon_i \in \{-1, +1\}$ is the aggressor trade sign:

| Clock | Sealing Threshold Condition | Microstructure Motivation |
| --- | --- | --- |
| `Time { interval_ns }` | $\lfloor t_i / \Delta t \rfloor > \lfloor t_{\text{open}} / \Delta t \rfloor$ | Standard calendar alignment (`1s`, `1m`, `1h`, `1d`) |
| `Tick { trades_per_bar: N }` | $\sum 1 \ge N$ | Synchronizes sampling to transaction arrival count |
| `Volume { lots_per_bar: V }` | $\sum v_i \ge V$ | Synchronizes sampling to physical share/contract turnover; restores approximate return normality |
| `Dollar { notional_per_bar: D }` | $\sum (P_i \cdot v_i) \ge D$ | Invariant to nominal price drift, splits, and inflation across multi-year horizons |
| `TickImbalance { threshold }` | $\left|\sum \epsilon_i\right| \ge \theta_T$ | Seals immediately when one-sided aggressive sweeping signals informed order flow (López de Prado) |
| `VolumeImbalance { threshold_lots }` | $\left|\sum \epsilon_i v_i\right| \ge \theta_V$ | Captures institutional volume sweeps (`VPIN`-aligned clock) |
| `DollarImbalance { threshold_notional }` | $\left|\sum \epsilon_i P_i v_i\right| \ge \theta_D$ | Notional-invariant informed-flow imbalance bars |
| `TickRun { threshold }` | $\max\!\left(\sum \mathbb{I}[\epsilon_i=+1], \sum \mathbb{I}[\epsilon_i=-1]\right) \ge \theta_{RT}$ | Detects persistent metaorder child-order splitting streaks |
| `VolumeRun { threshold_lots }` | $\max\!\left(\sum_{\epsilon_i=+1} v_i, \sum_{\epsilon_i=-1} v_i\right) \ge \theta_{RV}$ | Volume-weighted one-sided metaorder run detection |

---

## Point-in-Time (`PIT`) fundamental causality

Backtesting accounting ratios against fiscal quarter-end dates (`period_end_ns`) introduces severe
lookahead bias because corporate 10-Q and 10-K filings arrive weeks later and are frequently
restated.

Every fundamental disclosure in `Universe` and `MultiAssetEventSimulator` stores the tuple
$(\text{symbol}, \text{metric}, t_{\text{period\_end}}, t_{\text{known\_at}}, x)$ with enforced
validation $t_{\text{known\_at}} \ge t_{\text{period\_end}}$. At any simulation timestamp $t$,
`fundamental_as_of(symbol, metric, t)` resolves:

$$
x^*(t) = \operatorname*{arg\,max}_{(t_{\text{known\_at}} \le t)}\; t_{\text{known\_at}}
$$

returning `None` before the first public filing has been accepted. In `BarStepContext`, both
`price_history` ($0 \dots t$) and `return_history` ($0 \dots t-1$) are sliced strictly up to the
current bar close $t$, making future price or filing leakage impossible by type signature.
