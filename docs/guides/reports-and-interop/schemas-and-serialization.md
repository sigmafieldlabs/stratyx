---
description: Round-trip StrategySpec, RiskPolicy, OrderMandate and execution results as schema-validated JSON across Python, TypeScript and Rust.
---

# Validate and persist JSON configurations

Institutional quant desks separate research notebook exploration from production configuration management: a researcher tunes a `StrategySpec` or `OrderMandate` in Python, commits a canonical JSON artifact to version control, and loads that exact JSON into a browser WebAssembly risk viewer or a native Rust execution daemon.

In Stratyx, every declarative configuration (`StrategySpec`, `ExecMethod`, `OrderMandate`, `RiskPolicy`) and every analytical output (`BacktestMetrics`, `ReplayMetrics`, `ImplementationShortfallBreakdown`, `VenueScorecard`, `CscvPboResult`) derives from a single Rust `serde` + `schemars` definition (`schema/*.schema.json`), which code-generates Python `TypedDict` types (`stratyx.types`) and TypeScript interfaces (`stratyx/types`).

## Persist configurations and catch multi-issue schema errors

`StrategySpec` and `ExecMethod` use `"type"`-tagged `snake_case` discriminants (such as `"type": "avellaneda_stoikov"`, `"type": "kalman_pairs"`, or `"type": "almgren_chriss"`). In Python and JavaScript, `Feed.replay`, `Feed.compare_execution`, and `Universe.backtest` accept either native dictionary/object builders or raw JSON strings directly; in Rust, `StrategySpec::from_json` and `serde_json` deserialize and run `.validate()` across all constraints simultaneously.

[persist-strategy-and-mandate.py](../../examples/schemas-and-serialization/persist-strategy-and-mandate.py)

Notice three cross-language guarantees in the output:

1. **Deterministic replay parity:** Loading the serialized Avellaneda–Stoikov `StrategySpec` (`quote_lots = 25`, `max_inventory_lots = 200`) and `RiskPolicy` (`max_order_lots = 50`, `max_position_lots = 200`) from JSON produces the exact same `18` fills, `+25` ending inventory lots, and `+$26.30` net P&L in Python, JavaScript, and Rust.
2. **Mandate frontier reproducibility:** Loading the `25,000`-share `AAPL` buy `OrderMandate` (`30.0` minutes, `6` slices, `$185.00` arrival price) from JSON reproduces `TWAP` (`4.50` bps expected shortfall, `17.93` bps timing risk) alongside `Almgren-Chriss` (`7.01` bps expected shortfall, `4.58` bps timing risk).
3. **All-at-once domain validation:** Passing `"entry_z": 0.5, "exit_z": 1.2, "stop_z": 0.4` alongside `"gross_leverage": -1.0` does not fail on the first error and hide the second—it collects **both** violations (`kalman_pairs.z_thresholds` and `kalman_pairs.gross_leverage`) into a single `ValidationError.issues` / `ValidationReport`.

## Archive structured backtest and TCA audit trails

For compliance sign-off and regression databases, every run exposes its complete numerical telemetry as structured JSON (`bt.results` in Python, `bt.resultsJson()` in JavaScript, and `serde_json::to_string(&bt.results)` in Rust), while `Tca.evaluate` (`evaluate_tca_json` in Rust) evaluates standalone Perold 4-part Implementation Shortfall requests directly over JSON.

[audit-results-json.py](../../examples/schemas-and-serialization/audit-results-json.py)

The serialized `BacktestMetrics` document preserves the strategy title (`'Kalman Dynamic-Beta Pairs'`), all `1,044` equity curve points ending at `$1,022,065.88`, annualized Sharpe (`0.13`), Probabilistic Sharpe Ratio (`60.1%`), and nested `PortfolioRiskMetrics` (`1.96%` Cornish–Fisher `99%` `VaR`). Likewise, `Tca.evaluate` decomposes the `10,000`-share buy order (`9,500` shares filled at `$185.12` against `$185.00` decision, `$185.04` arrival, and `$185.30` horizon close plus `$19.00` fees) into `$380.00` delay cost, `$760.00` execution impact, and `$150.00` unfilled opportunity cost (`7.08` bps total shortfall).
