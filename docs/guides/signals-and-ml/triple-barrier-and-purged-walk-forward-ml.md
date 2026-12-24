---
description: Prevent overlapping-label leakage with purged walk-forward Ridge-GBDT models in Runner.backtest and benchmark directional ML signals on Level-3 feeds.
learn: microstructure/4.4
---

# Train purged walk-forward microstructure ML

Standard $k$-fold cross-validation leaks future information whenever prediction targets span multiple bars. If sample $t$ predicts forward return $y_t = (P_{t+h} - P_t)/P_t$ over horizon $h = 6$ bars, then training labels $y_{t-5}, \dots, y_{t-1}$ depend directly on prices observed *after* time $t - 1$—contaminating the training fold with realized prices from the evaluation transition.

`MlModelSpec.walk_forward_ridge_gbdt` (`MlModelSpec.walkForwardRidgeGbdt` in JavaScript) eliminates overlapping-label leakage inside `Runner.backtest` by enforcing a strict causal purge and embargo buffer between the last training observation and the live prediction bar.

## Enforce causal purging and embargo gaps in walk-forward training

At decision bar $t$ with prediction horizon $h = \text{target\_horizon\_bars}$ and embargo width $e = \text{purge\_embargo\_bars} \ge h$, Stratyx restricts the active rolling training window of length $W$ strictly to indices $s$ whose forward label closes at or before $t$:

$$
s \in \big[\, t - \max(e, h) - W,\;\; t - 1 - \max(e, h) \,\big], \qquad y_s = \frac{P_{s+h} - P_s}{P_s} \times 10{,}000
$$

Setting `purge_embargo_bars > target_horizon_bars` both **purges** every overlapping forward return label ($s + h \ge t$) and **embargoes** $e - h$ additional bars to absorb serial autocorrelation in order-flow features (`ofi_zscore`, `vpin_50`, `microprice_skew_bps`).

[purged-walk-forward-ml.py](../../examples/triple-barrier-and-purged-walk-forward-ml/purged-walk-forward-ml.py)

On 359 hourly `AAPL` bars from `2025-01-02` to `2025-05-30`, `PurgedMicroMl` trains on four causal features (`ofi_zscore`, `vpin_50`, `microprice_skew_bps`, `frac_diff_close`) over an 80-bar window refitted every 20 bars, predicting 6-bar forward returns behind an 8-bar purge-and-embargo gap. Gating entries on out-of-fold directional confidence (`confidence >= 0.60`) and requiring predicted alpha to exceed `1.25x` estimated round-trip transaction cost compounds \$250,000.00 to \$276,647.59 (+10.7% net return) at a 3.60 annualized Sharpe (95.4% `PSR`) and 4.10% maximum drawdown.

> [!WARNING]
> Always set `purge_embargo_bars >= target_horizon_bars`. Even if Stratyx clamps the internal label boundary at $\max(e, h)$ to prevent direct future price lookahead, adding 2 to 5 extra embargo bars beyond `target_horizon_bars` guards against lagged feature autocorrelation right after regime shifts.

## Benchmark directional ML signals against L3 taker fees

A microstructure model with positive mid-to-mid predictive power can still lose money on a Level-3 limit order book if it crosses the bid-ask spread aggressively on low-conviction signals. Replaying `StrategySpec::MlMicrostructure` (`type: "ml_microstructure"`) on `datasets.l3_equity_feed()` exposes this exact gross-versus-net microstructure hurdle.

[l3-ml-microstructure.py](../../examples/triple-barrier-and-purged-walk-forward-ml/l3-ml-microstructure.py)

Blending normalized Level-1 `OFI` (`0.65` weight) and top-of-book queue imbalance (`0.35` weight) with an `entry_threshold` of `0.45` and 20-lot clips triggers 23 fills (440 lots, 12 round-trips) across 606 `AAPL` L3 events. Notice the component bridge: the signal achieves positive gross execution quality (+0.34 bps spread capture and +0.28 bps post-fill markout), yet because `95.7%` of fills cross aggressively (`4.3%` Maker ratio) on a venue charging +2.5 bps taker fees, explicit fees pull net PnL to -\$17.39 (-2.14 bps of notional). Raising `entry_threshold` above round-trip taker fees—or executing predictions passively via skewed maker quotes—is essential at tick frequency.
