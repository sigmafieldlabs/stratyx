# Risk, OEMS, wire protocols and reports

## Tail Value at Risk (`VaR`) and Expected Shortfall (`CVaR`)

Given period returns $\{r_1, \dots, r_T\}$ with mean $\hat{\mu}$, standard deviation $\hat{\sigma}$,
skewness $\hat{S}$, and excess kurtosis $\hat{K}$, `PortfolioRiskMetrics::from_returns` computes:

- **Historical `VaR` and `CVaR` at confidence $\alpha \in \{0.95, 0.99\}$:** Empirical lower
  $(1 - \alpha)$-quantile loss $q_{1-\alpha}$ and tail conditional mean loss
  $\text{CVaR}_{\alpha} = -\mathbb{E}[r_t \mid r_t \le -q_{1-\alpha}]$.
- **Cornish–Fisher fourth-moment `VaR`:** Adjusts the standard normal quantile $z = \Phi^{-1}(1 - \alpha)$
  for non-Gaussian negative skewness and fat tails:
  $$
  z_{\text{CF}} = z + \frac{z^2 - 1}{6}\hat{S} + \frac{z^3 - 3z}{24}\hat{K} - \frac{2z^3 - 5z}{36}\hat{S}^2,
  \qquad \text{VaR}_{\alpha}^{\text{CF}} = \max\!\big(0, -(\hat{\mu} + z_{\text{CF}}\,\hat{\sigma})\big)
  $$

---

## Five-stage synchronous pre-trade risk firewall (`SEC Rule 15c3-5`)

Every outbound order routed through `LiveEngineRunner` or `LiveStrategySession` must clear five
synchronous, zero-allocation firewalls in order before touching the wire:

1. **Hardware-atomic `KillSwitch` & `TradingStateSwitch`:** `Enabled`, `ReduceOnly` (permits only
   exposure-reducing orders), or `Disabled` (hard block + `Cancel-On-Disconnect` mass cancel).
2. **`PreTradeRiskGate` (`15c3-5`):** Evaluates single-order clip limit (`max_order_qty`), projected
   worst-case open + settled net inventory (`max_position_qty`), fat-finger limit-price collar around
   reference mid (`price_collar_bps`), and intraday peak-to-trough cash drawdown (`max_drawdown_cash`).
3. **`OtrThrottle` (`MiFID II RTS 9`):** Blocks new submissions when `(orders_sent / max(1, fills))`
   exceeds `max_otr` after `otr_grace_orders`.
4. **`DuplicateLoopGuard`:** Detects runaway callback loops emitting more than $N$ identical
   `(symbol, side, price, qty)` orders inside `loop_window_ns`.
5. **`OrderRateLimiter`:** Per-venue token-bucket burst and sustained messages/second throttle.

---

## Binary wire protocols & `STRX` audit journals

- **`NASDAQ ITCH 5.0` & `MoldUDP64` (`stratyx::wire`):** Zero-copy big-endian cursor parsing
  `MoldUDP64` packet headers and `ITCH` `AddOrder`, `OrderExecuted`, `OrderCancel`, `OrderDelete`,
  and `OrderReplace` messages directly into `BookEvent`s.
- **`CME iLink3 / MDP 3.0 SBE`:** Zero-copy little-endian `SbeMessageHeader` (`block_length`,
  `template_id`, `schema_id`, `version`) and repeating `SbeGroupCursor` book-level iterators.
- **`FIX 4.2 / 4.4` (`FixExecutionAdapter`):** Zero-allocation `SOH`-delimited tag/value encoder,
  `CheckSum(10)` verifier, sequence-number state machine (`Logon`, `Heartbeat`, `TestRequest`,
  `ResendRequest`, `NewOrderSingle(35=D)`, `OrderCancelRequest(35=F)`, `ExecutionReport(35=8)`).
- **`STRX` Replay Journal:** Append-only binary event frames stamped with monotonic sequence numbers
  and `CRC32C` payload checksums so live sessions can be replayed deterministically offline.

---

## Six institutional tearsheets & 80-column blotters

Every Tier-1 outcome implements the uniform display contract (`Display` / `str(out)` / `toText()`
for 80-column Unicode desk blotters; `toHtml()` / `_repr_html_()` / `.show()` for self-contained,
zero-CDN light/dark inline-SVG HTML5 tearsheets):

1. **Multi-Asset Strategy Backtest (`BacktestRun` / `ScriptBacktestRun`):** 45-metric gross/net/benchmark
   scorecard, log/linear equity + benchmark + underwater SVG, rolling Sharpe/volatility/beta,
   monthly return heatmap, drawdown episode table, cost attribution, and trade ledger.
2. **Level-3 Microstructure Replay (`ReplayRun`):** Spread capture vs inventory drift vs maker-rebate
   P&L decomposition, BBO midprice + fill markers, signed inventory trajectory, and `CancelReject`
   race telemetry.
3. **Optimal Execution Frontier (`ExecutionComparison`):** Expected shortfall vs timing-risk
   frontier SVG and slice-by-slice liquidation schedules (`TWAP`, `VWAP`, `POV`, `AC`, `OW`).
4. **Coupled Basket Execution (`BasketExecutionRun`):** Per-asset coordinated liquidation curves and
   cross-impact cost summary.
5. **Alpha Tournament (`StrategyComparison`):** Multi-trial leaderboard with `PSR`, `DSR`, and
   `CSCV` logit distribution + `PBO` gauge.
6. **Out-of-Sample Walk-Forward & Post-Trade `TCA` (`WalkForwardRun`, `TcaRun`):** Fold-by-fold
   `IS -> OOS` retention matrix, Perold 4-part `IS` waterfall, and `MiFID II` venue scorecards.
