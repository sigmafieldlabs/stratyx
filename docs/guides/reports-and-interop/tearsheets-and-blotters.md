---
description: Format 80-column ASCII desk blotters, intercept self-contained HTML5 inline-SVG tearsheets with custom show handlers and rehydrate stored JSON summaries.
---

# Render tearsheets, blotters and custom themes

Every Tier-1 Stratyx outcome (`ReplayOutcome` / `ReplayRun`, `BacktestOutcome` / `BacktestRun`, `ExecutionOutcome`, `BasketExecutionOutcome`, `TournamentOutcome`, `WalkForwardOutcome`, `TcaOutcome`, and `ScriptBacktestRun`) carries two synchronized views of the same `Report`:

1. **80-column plain-text desk blotter (`to_text()` / `toText()` / `Display`):** Clamped strictly to `80` Unicode columns for terminal logs, SSH tmux panes, and CI diff assertions.
2. **Zero-CDN self-contained HTML5 + inline-SVG tearsheet (`to_html()` / `toHtml()` / `.show()`):** Embeds responsive CSS custom properties (`prefers-color-scheme: light dark`), dual light/dark vector brand lockups (`lg-light`, `lg-dark`), automated health badges, and pure-Rust inline `<svg>` charts with zero external JavaScript or network requests.

## Capture blotters and custom `.show()` HTML sinks

By default, `.show()` renders inline inside Jupyter/IPython notebooks, writes and opens a temporary `.html` document on native desktops, or mounts an auto-sized `<iframe>` when passed a DOM container element in browser applications. Calling `set_show_handler` (`setShowHandler` in JavaScript) installs a custom callback so web servers, desktop shells, or test harnesses can capture the generated HTML5 tearsheet directly in memory.

[capture-tearsheet-html.py](../../examples/tearsheets-and-blotters/capture-tearsheet-html.py)

Replaying the Avellaneda–Stoikov market maker across the `606`-event `AAPL` Level-3 session (`-1.5` bps maker rebate, `+2.5` bps taker fee) formats a `62`-line plain-text blotter whose widest row is exactly `80` columns (`+$26.30` net MTM P&L, `100%` passive maker share, `+1.88` bps spread capture). Calling `run.show()` dispatches `1` complete HTML5 document containing `7` inline `<svg>` elements (`2` light/dark brand lockups plus `5` microstructure P&L, BBO midprice, and inventory charts). Resetting `set_show_handler(None)` (`setShowHandler(null)`) restores the default host display behavior.

## Rehydrate stored JSON summaries and select themes

In distributed trading architectures, an execution daemon or database worker often persists lightweight JSON metrics rather than storing full HTML documents. Passing a `TearsheetSummary` dictionary or JSON string to `render_tearsheet` (`renderTearsheet` in JavaScript, `render_tearsheet_from_json` in Rust) reconstructs both the `80`-column desk blotter and the self-contained HTML5 inline-SVG tearsheet on demand.

[rehydrate-json-tearsheet.py](../../examples/tearsheets-and-blotters/rehydrate-json-tearsheet.py)

From a compact JSON summary (`2.45` Net Sharpe, `96.4%` Deflated Sharpe, `3.85%` Max Drawdown, `1,420` fills, and a `4`-component Perold TCA breakdown totaling `+9.18` bps or `$+170.00` after a `-15.50` fee rebate), Stratyx regenerates the aligned `80`-column blotter and `5` inline `<svg>` vector graphics including the cumulative equity curve, underwater drawdown chart, and Perold Implementation Shortfall waterfall.

> [!TIP]
> In Rust, pass `ReportTheme::Light` or `ReportTheme::Dark` to `report.to_html_with_theme(theme)` or `render_tearsheet_from_json(&json, theme)` when embedding tearsheets inside a fixed-palette PDF exporter or dark-only trading terminal; `ReportTheme::Auto` emits CSS `@media (prefers-color-scheme: dark)` rules plus `[data-theme="light"|"dark"]` attribute overrides.
