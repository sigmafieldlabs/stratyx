---
description: Parse your own Level-3 Market-By-Order CSV streams, single- and multi-asset OHLCV bar tables, and post-trade venue fill blotters.
learn: microstructure/1.2
numbers: [0.01]
---

# Bring your own market data

Stratyx ingests plain CSV text (and, in Python and Rust, DataFrames, Parquet buffers, and binary
`Databento DBN` streams) through deterministic, multi-issue parsers that convert external decimals
into exact `PriceTicks` and `LotQty` at the boundary.

## Parse custom Level-3 events and OHLCV feeds

`Feed.from_l3_csv(csv_text, price_scale)` expects seven columns:
`ts_ns,action,symbol,order_id,side,price,qty`, where `action` is one of `add`, `cancel`, `execute`,
`update_level`, or `clear`, and `price_scale` maps decimal prices to integer ticks (`100.0` for
\$0.01 ticks):

$$p_{\text{ticks}} = \operatorname{round}(p \times \text{price\_scale})$$

For bar-level single-instrument series, `Feed.from_bars_csv(csv_text, price_scale)` parses
`symbol,open_ns,close_ns,open,high,low,close,volume` while enforcing $0 < \text{low} \le
\text{open}, \text{close} \le \text{high}$ and $\text{close\_ns} \ge \text{open\_ns}$ on every row:

[custom-l3-csv.py](../../examples/bring-your-own-market-data/custom-l3-csv.py)

Replaying `Strategy.avellaneda_stoikov` (`quote_lots = 10`, `volatility_ticks = 0.5`) over the
8-event custom `MSFT` order-book session executes `2` passive round-trip fills around the
\$415.00–\$415.04 inside market for \$1.35 net P&L.

> [!NOTE]
> On an `execute` row in Level-3 CSV (`ts_ns,execute,symbol,maker_order_id,side,price,qty`), `side`
> records the **aggressor** direction (`Buy` lifts a resting ask; `Sell` hits a resting bid), while
> `order_id` identifies the resting maker order being depleted.

## Build a custom multi-asset universe and TCA blotter

`Universe.from_bars_csv` groups multi-symbol `OHLCV` rows by `symbol`, sorts each series
chronologically by `close_ns`, and aligns at least 4 common bars (`3` return periods) into a
row-major close and return matrix. For post-trade execution audits, `Tca.from_fills_csv` parses nine
columns (`fill_ns,venue,symbol,side,qty,fill_price,mid_at_fill,mid_plus_1s,fee_cash`), where
negative `fee_cash` denotes a maker rebate earned from an inverted or maker-taker exchange:

[custom-universe-csv.py](../../examples/bring-your-own-market-data/custom-universe-csv.py)

Across the 5 aligned `AAPL` and `MSFT` bars (`4` return periods), a 2-bar `trend_carry` backtest
finishes at \$1,000,156 equity. Auditing the 3-fill `AAPL` blotter (`IEX_DARK`, `EDGX_INV`, and
`NASDAQ`) attributes `0.51` bps (\$18.89) of total Implementation Shortfall across the `3` venues.
