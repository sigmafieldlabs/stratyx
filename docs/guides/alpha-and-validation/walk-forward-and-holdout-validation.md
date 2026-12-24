---
description: Partition multi-asset strategy selection into zero-lookahead Holdout, RollingWalkForward and AnchoredWalkForward folds and measure out-of-sample Sharpe retention.
learn: microstructure/5.1
---

# Validate out-of-sample with walk-forward folds

A tournament over the full historical sample scores every strategy on the same bars used to pick the winner. `Universe.walk_forward` (`universe.walkForward` in JavaScript) enforces strict chronological separation: on each fold $k$, Stratyx selects the winning candidate solely on the in-sample training slice $[t_k^{\text{tr,start}}, t_k^{\text{tr,end}})$, freezes that selection, and trades it out-of-sample across $[t_k^{\text{oos,start}}, t_k^{\text{oos,end}})$—charging full turnover and square-root impact costs at every fold hand-off where the selected winner switches.

## Stitch rolling walk-forward folds across regime shifts

In **`RollingWalkForward`**, a fixed-length training window of $L_{\text{train}}$ bars slides forward by $L_{\text{test}}$ bars per fold, allowing model selection to adapt as older market regimes roll off. `WalkForwardOutcome` (`WalkForwardRun` in JavaScript and Rust) reports the stitched out-of-sample equity curve and the **Sharpe Retention Ratio**:

$$
\text{Retention} = \frac{\text{SR}_{\text{OOS}}}{\overline{\text{SR}}_{\text{IS}}}, \qquad \overline{\text{SR}}_{\text{IS}} = \frac{1}{K} \sum_{k=1}^{K} \text{SR}_{\text{IS},k}
$$

[rolling-walk-forward.py](../../examples/walk-forward-and-holdout-validation/rolling-walk-forward.py)

Evaluating four distinct archetypes (`TSMOM 10d`, `TSMOM 30d`, `Kalman 1.9z`, `PIT EPS L/S`) on `datasets.multi_asset_universe()` with 252-day (1-year) rolling training windows and 126-day (6-month) out-of-sample test blocks produces 7 stitched folds spanning 791 out-of-sample bars. Notice how the fold selector adapts across macro regimes—rotating between `PIT EPS L/S` (Folds 3 and 7) and `Kalman 1.9z` (Folds 4–6)—to retain `74.9%` (`0.75` ratio) of its `0.71` mean in-sample Sharpe out-of-sample (`0.53` stitched OOS Sharpe, -5.72% OOS max drawdown, \$68.0K total friction including fold transitions).

## Compare a single holdout split against anchored walk-forward

`Universe.walk_forward` supports three sample-splitting protocols:

- **`Holdout`** (`test_periods=None` in Python): trains once on `[0 .. train_periods)` and evaluates a single static winner over `[train_periods .. T)`.
- **`RollingWalkForward`** (`anchored=False`): fixed-width sliding window `[t - train_periods .. t)` for non-stationary regime adaptation.
- **`AnchoredWalkForward`** (`anchored=True`): expanding window `[0 .. t)` anchored at bar `0`, accumulating statistical power when data-generating parameters are stationary.

[anchored-vs-holdout.py](../../examples/walk-forward-and-holdout-validation/anchored-vs-holdout.py)

Splitting the 1,043-bar equity universe at bar 520 (`Holdout`) happens to select one candidate on a flat early window (`is = 0.04`) that rallies later (`oos = 0.50`, `ret = 14.13`), illustrating how sensitive a single chronological split is to its cut date. `AnchoredWalkForward` (`initial_train_periods = 360`, `test_periods = 130` across 6 folds and 683 OOS bars) provides a far more balanced audit: expanding training windows select `TSMOM 30d` in Folds 1–3 before switching to `Kalman 1.9z` in Folds 4–6 as sample size grows, delivering a `0.21` stitched OOS Sharpe against a `0.22` mean IS Sharpe (`93.5%` / `0.93` retention, -2.49% OOS max drawdown, \$38.3K friction).

> [!WARNING]
> Re-tuning `train_periods`, `test_periods`, or the candidate pool repeatedly until `oos_sharpe` looks attractive turns out-of-sample walk-forward validation back into an in-sample search. Fix your fold geometry from economic horizon rules (such as annual training and semi-annual or quarterly testing) before inspecting stitched OOS returns.
