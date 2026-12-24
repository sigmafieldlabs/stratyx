---
description: Tour Stratyx's compiled-in Level-3 equity, crypto perpetual and FX spot feeds, multi-asset research universes, and raw CSV fixtures.
learn: microstructure/1.1
numbers: [0.01, 0.10, 0.1, 0.00001]
---

# Explore bundled cross-asset datasets

Stratyx compiles deterministic market feeds, multi-asset bar universes, and raw CSV fixtures
directly into the Rust binary (`stratyx::datasets`). Because zero disk or network I/O is required,
the exact same datasets run identically in native Rust binaries, Python notebooks, Node.js test
suites, and browser WebAssembly workers.

## Level-3 feeds and raw CSV fixtures

Three compiled-in Level-3 Market-By-Order (`MBO`) sessions span distinct tick scales and asset-class
microstructures:

| Dataset | Symbol | Tick size (`price_scale`) | Microstructure profile |
| --- | --- | --- | --- |
| `l3_equity_feed()` | `AAPL` | \$0.01 (`100`) | `606` intraday US equity MBO events with multi-level resting depth and alternating aggressive sweeps. |
| `l3_crypto_perp_feed()` | `BTCUSDT` | \$0.10 (`10`) | `261` continuous 24/7 perpetual futures CLOB events around order-book touch replenishment. |
| `l3_fx_spot_feed()` | `EURUSD` | \$0.00001 (`100,000`) | `225` institutional FX ECN fractional `0.1`-pip quote and sweep events. |

Alongside the live `Feed` constructors, `datasets.file(name)` returns raw compiled-in CSV text for
`"aapl_l3.csv"` (`26` rows), `"multi_venue_fills.csv"` (`7` rows), and `"pit_fundamentals.csv"`
(`35` rows) so you can inspect exact column headers before formatting your own exports:

[l3-feeds-tour.py](../../examples/bundled-datasets/l3-feeds-tour.py)

## Multi-asset research universes

For cross-sectional factor research, macro trend-carry, and cointegrated relative-value backtesting,
three pre-aligned `Universe` datasets cover equities, futures, and fixed income:

- **`multi_asset_universe()` (`1,043` daily return periods):** Five liquid US equities (`AAPL`,
  `AMZN`, `JPM`, `MSFT`, `NVDA`) paired with pre-registered `SPY` benchmark bars and SEC
  filing-lagged quarterly `eps` disclosures.
- **`multi_asset_macro_futures_universe()` (`782` daily return periods):** Five CTA futures
  contracts across equity index (`ES`), 10-year Treasury (`ZN`), Euro FX (`E6`), gold (`GC`), and
  WTI crude (`CL`).
- **`rates_credit_rv_universe()` (`543` daily return periods):** Treasury tenors, OIS swaps, and
  investment-grade credit basis legs (`CDXIG`, `IGCORP`, `SOFR10Y`, `UST10Y`, `UST2Y`).

[multi-asset-universes-tour.py](../../examples/bundled-datasets/multi-asset-universes-tour.py)

> [!TIP]
> All bundled generators use deterministic integer LCG and trigonometric schedules with fixed seeds,
> guaranteeing bit-identical prices, fills, and Sharpe ratios across operating systems and CPU
> architectures.
