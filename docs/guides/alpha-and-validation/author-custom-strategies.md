---
description: Write custom stateful Level-3 order-book strategies, zero-lookahead Point-in-Time multi-asset callbacks and intraday multi-symbol OCO bracket backtests.
learn: microstructure/5.1
---

# Author custom event-driven and bar strategies

Built-in `StrategySpec` templates cover standard market-making, statistical arbitrage, and factor workflows, while Stratyx exposes three zero-lookahead custom-code interfaces matched to your strategy's clock speed:

1. **Nanosecond Level-3 (`Feed.replay_custom`):** stateful `on_book_top` and `on_fill` callbacks inside the `ExactL3Fifo` queue-position matching engine.
2. **Daily / Cross-Sectional (`Universe.backtest_custom`):** causal `BarStepContext` step callbacks with filing-lagged Point-in-Time (`known_at_ns`) fundamentals and square-root market impact.
3. **Intraday Multi-Asset (`run_mft_bars_backtest` / `MultiAssetEventSimulator`):** event-driven multi-symbol `OHLCV` execution with intrabar `Limit`, `Stop`, and One-Cancels-the-Other (`OCO`) `submit_bracket` orders.

## Snipe L3 microprice dislocations with stateful fill tracking

`Feed.replay_custom` (`Feed.replayCustom` in JavaScript) drives either a `(ctx, bbo)` function or a stateful strategy object implementing `on_book_top(ctx, bbo)` and `on_fill(order_id, side, price, qty)` (`EngineStrategy` in Rust).

[custom-l3-sniper.py](../../examples/author-custom-strategies/custom-l3-sniper.py)

Every 8th book-top update across 606 `AAPL` Level-3 events, `MicropriceSniper` cancels stale orders and posts a 20-lot `post_only` passive bid or ask only when depth-weighted microprice leads arithmetic mid-price by more than 0.35 cents (`0.35` ticks). Passive queue execution fills 20 lots (`100%` Maker share, +0.54 bps spread capture and +0.54 bps post-fill markout) for +\$0.56 net profit (+1.50 bps of notional) with zero `CancelReject` wire races.

## Blend Point-in-Time fundamentals with causal momentum

Backtesting fundamental ratios from restatement-contaminated or unlagged quarterly dates introduces severe look-ahead bias: Q1 earnings ending March 31 are not publicly tradable until the SEC 10-Q filing arrives weeks later. At each decision step $t \in [0, T)$, `BarStepContext` truncates `price_history` strictly to $0 \dots t$ and gates `ctx.fundamental(symbol, metric)` on `known_at_ns <= ctx.timestamp_ns`:

$$
s_{i,t} = \max\!\big(0.05,\; \text{EPS}_{i,t}^{\text{PIT}} \cdot (1 + 2 \, r_{i,t-20:t})\big), \qquad w_{i,t} = \frac{s_{i,t}}{\sum_{j=1}^{N} s_{j,t}}
$$

[custom-causal-pit-alpha.py](../../examples/author-custom-strategies/custom-causal-pit-alpha.py)

Across 1,043 daily bars on `datasets.multi_asset_universe()` (`AAPL`, `AMZN`, `JPM`, `MSFT`, `NVDA` against `SPY`), `CausalPitMomentum` compounds \$1,000,000 to \$2,224,848.62 (+122.5% total return, +21.31% `CAGR`) net of \$92.4K in transaction costs, achieving a 1.38 annualized Sharpe (99.7% `PSR`), -15.27% maximum drawdown, and a +1.62 Information Ratio (+9.88% annualized $\alpha$) over `SPY`.

> [!NOTE]
> Use `Universe.custom_strategy(name, step_fn)` (`universe.customStrategy` in JavaScript) whenever you want to pass your causal Python, JavaScript, or Rust callback directly into `Universe.compare` or `Universe.walk_forward` alongside built-in `StrategySpec` candidates.

## Execute intraday OCO take-profit and stop-loss brackets

Close-only bar vectors cannot model intrabar stop-outs or limit take-profits triggered by bar highs and lows. `run_mft_bars_backtest` (`runMftBarsBacktest` in JavaScript, `MultiAssetEventSimulator` in Rust) replays timestamp-ordered multi-symbol `OHLCV` bars with linked `OCO` bracket orders (`submit_bracket`).

[intraday-mft-brackets.py](../../examples/author-custom-strategies/intraday-mft-brackets.py)

On bar 1, `on_bar` submits 100-lot `Buy` brackets on both `AAPL` (\$185.10 close) and `NVDA` (\$120.10 close) with a `+1.0%` take-profit (`1.01`) and `-1.5%` stop-loss (`0.985`). On bar 2, `AAPL`'s intrabar high (\$187.40) fills the take-profit limit and cancels its stop-loss peer, while `NVDA`'s intrabar low (\$117.80) triggers the stop-loss and cancels its take-profit peer—producing 4 total fills (\$5.42 in explicit fees, \$99,989.04 ending equity) and leaving both `AAPL` and `NVDA` cleanly flat at 0 lots on bar 3.
