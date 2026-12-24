---
description: Eliminate fundamental look-ahead bias by gating financial ratios on SEC public filing timestamps (known_at_ns) rather than fiscal period-end dates.
learn: microstructure/5.1
---

# Build a point-in-time universe

A fiscal quarter ending March 31 (`period_end_ns`) is typically not disclosed to public markets
until the company's Form 10-Q is filed weeks later (`known_at_ns`). Feeding fiscal period-end dates
into a daily backtest leaks future earnings announcements into April and early-May portfolio weights.

Stratyx enforces strict Point-in-Time (`PIT`) causality on every `FundamentalPoint`:

1. **Ingestion invariant:** `known_at_ns >= period_end_ns` is validated on every row—a disclosure
   cannot become publicly known before its fiscal period closes.
2. **Causal query gate:** `fundamental_as_of(symbol, metric, as_of_ns)` returns the latest record
   satisfying $\text{known\_at\_ns} \le \text{as\_of\_ns}$, and `None` / `undefined` when no filing
   has yet been published.

## Verify filing-lag causality

Attach a `fundamentals_csv` table (`symbol,period_end_ns,known_at_ns,metric,value`) where Q4 `eps`
(`1.88`) was filed in mid-February, while Q1 `eps` (`2.65`) and a newly introduced `fcf_yield`
metric (`0.042`) cover the quarter ending March 31 (`1680220800000000000`) but are filed on May 15
(`1684108800000000000`). Query the universe on May 8 (`1683504000000000000`, seven days before the
filing) and again on May 15:

[filing-lag-causality.py](../../examples/point-in-time-universes/filing-lag-causality.py)

On May 8—more than five weeks after Q1 ended—`fundamental_as_of` still returns Q4's `1.88` for `eps`
and `none` for `fcf_yield`. Only at the May 15 filing timestamp do `2.65` and `0.042` become
visible.

> [!WARNING]
> In JavaScript, IEEE-754 `Number` values have exact integer precision up to $2^{53} - 1$, while
> 21st-century Unix nanosecond timestamps sit near $1.7 \times 10^{18}$ (ULP spacing of `256` ns).
> Whole-second timestamps (`...000000000`) represent exact IEEE-754 integers across Python,
> JavaScript, and Rust.

## Backtest a causal filing-driven rotation

Inside `Universe.backtest_custom`, Stratyx passes a `BarStepContext` at each decision bar $t$ whose
`ctx.fundamental(symbol, metric)` method automatically binds `as_of_ns = ctx.timestamp_ns`:

[pit-universe-backtest.py](../../examples/point-in-time-universes/pit-universe-backtest.py)

On steps `0` and `1` (May 1 and May 8), `AAPL` trails `MSFT` on trailing Q4 `eps` (`1.88` vs
`2.32`), so the strategy holds `[-0.5, 0.5]` (short `AAPL`, long `MSFT`). On step `2` (May 15), the
10-Q filings arrive (`AAPL` `2.65` vs `MSFT` `2.45`), flipping target weights to `[0.5, -0.5]` just
ahead of `AAPL`'s subsequent rally to \$180.00 and growing \$1,000,000 starting capital to
\$1,033,672.77.
