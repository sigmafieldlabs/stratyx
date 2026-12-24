# Methods and validation

These pages define the quantitative models, fixed-point microstructure conventions, stochastic
control solvers, and verification tolerances implemented in Stratyx. Read them alongside the task
guides whenever you want the exact formula, timing rule, or sign convention behind an output.

| Page | Covers |
| --- | --- |
| [Order books and queue physics](order-books-and-queues.md) | `L3SlabBook` FIFO and Pro-Rata matching, Stoikov microprice, `Post-Only` / `Iceberg` / `STP`, wire latency queues, and passive queue-depletion models |
| [Bar clocks and point-in-time data](bars-and-pit-data.md) | Time, activity (`Tick`, `Volume`, `Dollar`), signed-imbalance, and run bar clocks; `known_at_ns <= ts_ns` Point-in-Time fundamental causality |
| [Optimal execution and impact](execution-and-impact.md) | `TWAP`, U-shape `VWAP`, `POV`, Almgren–Chriss hyperbolic trajectories, Obizhaeva–Wang transient book resilience, and coupled cross-impact basket execution |
| [Electronic market making](market-making.md) | Avellaneda–Stoikov reservation price & optimal spread, quote-flicker hysteresis, and infinite-horizon bounded-inventory `GLFT` quoting |
| [Options smiles and DeFi AMMs](options-and-defi-amms.md) | Gatheral Raw-SVI arbitrage-checked implied-volatility calibration, Barone–Adesi–Whaley American options, `Uniswap v3` concentrated tick math, and `LVR` |
| [Signals, econometrics and ML](signals-econometrics-and-ml.md) | Multi-level `OFI`, `VPIN`, Kyle's $\lambda$, Roll spread, Johansen (1991) VECM cointegration, Kalman dynamic hedge ratios, Ozaki Hawkes MLE, fractional differentiation, and purged walk-forward ML |
| [Backtests and overfitting controls](backtests-and-overfitting.md) | Causal vector & `MFT` accounting, linear + square-root market impact, Probabilistic Sharpe (`PSR`), Bailey–López de Prado Deflated Sharpe (`DSR`), `CSCV / PBO`, and Walk-Forward validation |
| [TCA and venue scorecards](tca-and-markouts.md) | Perold 4-component Implementation Shortfall identity, benchmark slippage signs, post-fill adverse-selection markouts, and `MiFID II` venue scorecards |
| [Risk, OEMS, wire protocols and reports](risk-oems-and-reports.md) | Historical & Cornish–Fisher `VaR`/`CVaR`, `SEC Rule 15c3-5` 5-stage risk firewall, `FIX 4.2/4.4` / `ITCH 5.0` / `CME SBE` / `STRX` wire framing, and 6-tearsheet metric definitions |

---

## Shared conventions

- **Fixed-point prices and lots.** Inside order books, matching engines, pre-trade risk gates, and
  OMS ledgers, prices are exact 64-bit signed integer ticks (`PriceTicks(i64)`), quantities are
  whole lots (`LotQty(i64)`), fees/collars are tenths of a basis point (`Bps(i32)`, where
  `Bps(10) = 1.0 bps = 0.01%`), and timestamps are UTC nanoseconds since the Unix epoch
  (`UnixNanos(u64)`). `TickScale` converts decimal display prices via
  $\text{ticks} = \operatorname{round}(P \times \text{price\_scale})$.
- **Rates, weights and fees.** Returns, portfolio weights, and annualization rates are decimal
  fractions (`0.05` = `5%`). Maker fees use negative basis points for exchange maker rebates
  (`-1.5 bps` credits `1.5 bps` of executed notional to cash) and positive basis points for charges.
- **Sign conventions.**
  - Signed inventory $q_t > 0$ denotes a net long position; $q_t < 0$ denotes net short.
  - Implementation Shortfall (`IS`) and slippage are signed from the **trader's cost perspective**:
    positive bps (`+4.2 bps`) denotes execution cost worse than benchmark; negative bps
    (`-1.8 bps`) denotes price improvement.
  - Value at Risk (`VaR`) and Conditional Value at Risk (`CVaR` / Expected Shortfall) are reported
    as positive loss magnitudes (`VaR 95% = 1.85%`), while underwater drawdown trajectories are
    non-positive percentages (`<= 0.0%`).
- **Annualization.** Period return statistics scale by $\sqrt{N_{\text{yr}}}$ for volatility and
  Sharpe/Sortino ratios (`252.0` daily equity bars, `365.0` 24/7 crypto daily bars, or custom
  `periods_per_year`). Compound Annual Growth Rate (`CAGR`) compounds exact geometric growth over
  $T / N_{\text{yr}}$ years.
- **All-at-once validation.** Every constructor, CSV/DBN/Parquet parser, and JSON boundary collects
  all structural and domain violations into a single `ValidationReport` (`ValidationError.issues`),
  never panicking or emitting `NaN` silently.
