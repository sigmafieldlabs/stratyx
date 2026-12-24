---
description: Combine Order-Flow Imbalance, microprice skew and VPIN toxicity brakes across unified Runner.backtest scripts and custom L3 queue replays.
learn: microstructure/1.3
numbers: [2012, 2014]
---

# Measure OFI, VPIN and order-flow toxicity

Mid-price returns lag the order book. Before the best bid or best ask ticks higher, resting bid depth swells, ask queues deplete through cancellations and market buys, and the depth-weighted microprice tilts toward the ask. Cont, Kukanov and Stoikov (2014) formalise **Order-Flow Imbalance (`OFI`)** to capture signed net queue pressure at the touch, while Easley, López de Prado and O'Hara (2012) introduce **Volume-Synchronized Probability of Informed Trading (`VPIN`)** to detect one-sided toxic order flow.

## Trade directional pressure with OFI, microprice and a VPIN brake

At each top-of-book snapshot with best bid $(P_t^b, q_t^b)$ and best ask $(P_t^a, q_t^a)$, `DataSlice.bbo` exposes both queue imbalance $I_t \in [-1, 1]$ and the depth-weighted microprice $P_t^{\text{micro}}$:

$$
I_t = \frac{q_t^b - q_t^a}{q_t^b + q_t^a}, \qquad P_t^{\text{micro}} = \frac{P_t^b \, q_t^a + P_t^a \, q_t^b}{q_t^b + q_t^a}
$$

Inside `Runner.backtest`, `ctx.ofi(symbol, window)` maintains a rolling standardized `OFI` $z$-score and `ctx.vpin(symbol, buckets)` tracks volume-bucket flow toxicity in $[0, 1]$. Pairing an `OFI` + microprice entry rule with a `VPIN` circuit breaker lets a directional script ride normal queue pressure while flattening exposure when one-sided informed sweeps destabilise the spread.

[ofi-directional-signal.py](../../examples/microstructure-signals-ofi-and-vpin/ofi-directional-signal.py)

Over 359 hourly `AAPL` bars from `2025-01-02` to `2025-04-30` starting with \$250,000.00 cash, `OfiDirectional` enters 80% long or short `TWAP` holdings whenever the 16-bar `OFI` $z$-score exceeds 0.8 in magnitude with confirming microprice skew above 0.02 bps, and liquidates immediately if 20-bucket `VPIN` breaches 0.55. The script grows equity to \$266,323.46 (+6.5% total return, +33.45% annualized `CAGR`) with a 1.91 annualized Sharpe (81.3% Probabilistic Sharpe Ratio) and -6.55% maximum drawdown.

## Widen passive L3 quotes when queue toxicity rises

For passive market makers on a Level-3 limit order book, order-flow toxicity is an adverse-selection tax rather than a directional entry trigger. With `Feed.replay_custom` (`Feed.replayCustom` in JavaScript), an event-driven strategy inspects every `Bbo` update in `on_book_top` and every passive execution in `on_fill` inside Stratyx's `ExactL3Fifo` queue-depletion simulator.

[vpin-toxicity-brake.py](../../examples/microstructure-signals-ofi-and-vpin/vpin-toxicity-brake.py)

`VpinToxicityMaker` updates an exponential moving average of absolute queue imbalance ($\alpha_{\text{EMA}} = 0.15$) across all 606 `AAPL` Level-3 Market-By-Order events. When smoothed imbalance stays below 0.30, it posts 15-lot `post_only` quotes directly at the best bid and ask; whenever toxicity exceeds 0.30, it widens both quotes by \$0.02 (2 ticks) to step behind informed sweeps. Across 7 passive fills (100% Maker share, 105 lots traded), the toxicity brake preserves +0.58 bps of instantaneous spread capture and +0.62 bps post-fill markout, finishing with +\$4.41 net mark-to-market profit and a final toxicity reading of 0.080.

> [!TIP]
> Always pass `post_only=True` (`{ postOnly: true }` in JavaScript, `OrderFlags { post_only: true, .. }` in Rust) when refreshing defensive maker quotes. Without `post_only`, a quote submitted during a sudden BBO jump can cross the opposite touch and pay +2.5 bps taker fees instead of earning the -1.5 bps maker rebate.
