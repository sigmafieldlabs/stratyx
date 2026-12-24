---
description: Navigate Stratyx's five practitioner front doors, fixed-point tick and lot arithmetic, 80-column desk blotters, and self-contained HTML5 tearsheets.
learn: microstructure/1.1
---

# How Stratyx works

Stratyx separates quantitative trading workflows into two layers so daily research stays concise
while low-latency systems code retains direct control over memory and wire protocols:

1. **Tier-1 Practitioner Front Door:** Five high-level entry points—`Feed`, `Universe`,
   `OrderMandate`, `Tca`, and `Runner`—shared across Python, JavaScript, and `stratyx::prelude::*`
   in Rust.
2. **Tier-2 Engine Building Blocks:** Modular Rust crates (`stratyx::book`, `wire`, `data`,
   `signals`, `oms`, `execution`, `strategy`, `sim`, `analytics`, `reports`, and `live`) exposing
   slab-allocated order books, binary `ITCH`/`SBE`/`FIX` codecs, and synchronous risk gates.

## Choose a front door

Each front door owns one distinct trading-desk problem and consumes data you supply or load from
`datasets`—the engine never makes hidden network calls:

| Front door | Primary input | What it solves |
| --- | --- | --- |
| `Feed` | Single-instrument L3 `MBO`, `DBN`, Parquet, or `OHLCV` | Nine-clock bar resampling, FIFO queue-aware `replay` / `replay_custom`, and `compare_execution`. |
| `Universe` | Aligned multi-asset bars + `PIT` fundamentals | Square-root impact `backtest`, `DSR` + `CSCV / PBO` strategy `compare`, and `walk_forward`. |
| `OrderMandate` | Parent order size, horizon, volatility, impact | Single-stock and coupled multi-asset Matrix Almgren–Chriss execution schedules. |
| `Tca` | Post-trade venue fill blotter | Perold Implementation Shortfall waterfalls and MiFID II `+1s` venue markout scorecards. |
| `Runner` | Unified `Strategy` (`initialize` + `on_data`) | Event-driven multi-asset scripts with causal indicators, universe screeners, and `ExecutionModel` physics. |

The compiled-in `datasets` module provides deterministic, zero-I/O fixtures so every front door runs
identically in a terminal, notebook, or browser sandbox:

[front-doors.py](../../examples/how-stratyx-works/front-doors.py)

## Fixed-point ticks and lots

Floating-point rounding breaks price-time priority when `$0.01` increments accumulate `1e-16` drift.
Inside the matching engine and bar aggregators, every price and quantity is represented in exact
64-bit fixed-point arithmetic (`PriceTicks(i64)` and `LotQty(i64)`):

$$p_{\text{ticks}} = \operatorname{round}(p \times S_{\text{price}}), \qquad p = \frac{p_{\text{ticks}}}{S_{\text{price}}}$$

where $S_{\text{price}}$ is the instrument's `price_scale` (`100` for penny-tick US equities,
`100,000` for fractional-pip spot FX). High-level Python and JavaScript builders accept natural
decimal prices at the boundary and convert immediately into integer `PriceTicks` and `LotQty`.

> [!NOTE]
> Configuration records (`Strategy`, `ExecMethod`, `OrderMandate`, `RiskPolicy`) serialize to the
> same `snake_case` JSON schema across all three languages. JavaScript method names use `camelCase`,
> Python uses `snake_case`, and Rust uses typed fluent builders ending in `.build()?`.

## Results, blotters, and HTML5 tearsheets

Every simulation, execution frontier, backtest, or TCA audit returns a typed outcome pairing
machine-readable numbers (`.results`, typed `Float64Array` or NumPy buffers, and metric getters)
with a presentation `Report`:

- **Print the outcome** (`print(tca, end="")`, `console.log(tca.toText().trimEnd())`, or
  `print!("{tca}")`) for a deterministic 80-column ASCII desk blotter.
- **Call `.show()`** (`tca.show()` in Python/JS, `tca.show()?` in Rust) to render a self-contained,
  zero-CDN HTML5 + inline-SVG tearsheet with light/dark theme support.

[blotter-and-report.py](../../examples/how-stratyx-works/blotter-and-report.py)

On the bundled 7-fill `AAPL` execution blotter (VWAP \$185.0337 across 4 venues), total
Implementation Shortfall is `2.02` bps (\$279.70). Next, you will replay a queue-aware passive
market maker on Level-3 order-book data, run a multi-asset equity backtest against `SPY`, and build
an agency execution frontier.
