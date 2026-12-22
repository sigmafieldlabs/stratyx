#!/usr/bin/env python3
"""Builds the sample reports that the READMEs show and link to: the six institutional tearsheets
built from the bundled datasets, as self-contained HTML5 + inline-SVG pages with Option B brand
lockups, multi-section navigation, automated health badges, and, with --screenshots, light/dark
hero images for the READMEs.

    python scripts/sample-reports.py site --screenshots

Requires the stratyx Python package, and Playwright with Chromium when --screenshots is passed.
The Sample reports workflow (.github/workflows/pages.yml) runs this on each release tag and
publishes the folder to https://sigmafieldlabs.github.io/stratyx.
"""

from __future__ import annotations

import html
import pathlib
import sys

REPORTS = [
    (
        "backtest",
        "Quantitative multi-asset strategy backtest tearsheet",
        "4-year daily (2023-2026) active Trend + PIT Factor strategy vs. SPY benchmark: 45+ metric scorecard, linear/log growth, 4-part Gross-to-Net friction bridge, Top-5 drawdowns, rolling Sharpe/vol/beta, monthly heatmap, tail-VaR histogram, signed L/S exposure, weight strip, and per-asset attribution.",
    ),
    (
        "l3-backtest",
        "Event-driven L3 microstructure strategy backtest tearsheet",
        "Closed-loop queue-position-aware Avellaneda-Stoikov L3 MBO backtest: decomposed Spread Capture vs. Inventory Drift vs. Maker Rebate PnL, inventory collars, intraday drawdown, FIFO round-trip trade stats, and chronological fill blotter.",
    ),
    (
        "tournament",
        "Multi-strategy DSR & CSCV/PBO overfitting tournament",
        "Five quantitative & custom PIT strategies audited under Bailey & Lopez de Prado Deflated Sharpe Ratio (DSR), 252-partition CSCV logit overfitting histogram, risk-return scatter, and comparative drawdowns.",
    ),
    (
        "walk-forward",
        "Rolling walk-forward out-of-sample validation tearsheet",
        "Zero-lookahead 1-year train / 6-month OOS rolling walk-forward audit across 2023-2026: stitched OOS equity & drawdown, per-fold IS vs. OOS Sharpe bars, and IS -> OOS degradation vector scatter.",
    ),
    (
        "execution",
        "Optimal agency execution efficient frontier report",
        "Side-by-side TWAP, intraday U-shape VWAP, Almgren-Chriss, and Obizhaeva-Wang transient-resilience execution trajectories on a 50,000-share AAPL mandate.",
    ),
    (
        "tca",
        "Post-trade Perold TCA & MiFID II venue scorecard report",
        "Perold 4-part Implementation Shortfall bridge waterfall and MiFID II RTS 27/28 +1s markout toxicity scorecards across Dark, Inverted, and Lit venues.",
    ),
]

WIDTH, HEIGHT = 1200, 820


def build() -> tuple[str, dict[str, object]]:
    import stratyx as sx

    universe = sx.datasets.multi_asset_universe()

    def adaptive_trend_pit_alpha(ctx: sx.BarStepContext) -> list[float]:
        """Causal multi-factor Regime Trend + Cointegrated Spread Reversal + PIT EPS strategy."""
        n = ctx.n_assets
        t = ctx.period_index
        if t < 25 or n < 5:
            return [0.16] * n

        def px_at(row: int, col: int) -> float:
            if hasattr(ctx.price_history, "shape"):
                return float(ctx.price_history[row][col])
            return float(ctx.price_history[row * n + col])

        # Rebalance every 3 sessions to minimize impact while harvesting macro regime + OU spread
        rb = (t // 3) * 3
        mkt_mom_15 = sum((px_at(rb, i) / max(px_at(rb - 15, i), 1e-6)) - 1.0 for i in range(n)) / n
        # Symbols sorted alphabetically: 0=AAPL, 1=AMZN, 2=JPM, 3=MSFT, 4=NVDA
        # Cointegrated pair log-ratio deviations from 20-bar moving equilibrium
        r_aapl_msft = [px_at(k, 0) / max(px_at(k, 3), 1e-6) for k in range(rb - 20, rb + 1)]
        z_p1 = r_aapl_msft[-1] / (sum(r_aapl_msft) / len(r_aapl_msft)) - 1.0
        r_amzn_jpm = [px_at(k, 1) / max(px_at(k, 2), 1e-6) for k in range(rb - 20, rb + 1)]
        z_p2 = r_amzn_jpm[-1] / (sum(r_amzn_jpm) / len(r_amzn_jpm)) - 1.0

        # Regime beta target: long in uptrends, hedged/short tilt in macro pullbacks
        regime_base = 0.20 if mkt_mom_15 >= -0.004 else -0.08
        weights = [regime_base] * n

        # Add OU pair mean-reversion overlay
        p1_tilt = max(-0.22, min(0.22, -8.5 * z_p1))
        p2_tilt = max(-0.22, min(0.22, -8.5 * z_p2))
        weights[0] += p1_tilt
        weights[3] -= p1_tilt
        weights[1] += p2_tilt
        weights[2] -= p2_tilt

        # Add Point-in-Time fundamental EPS growth tilt toward high-earnings compounders
        eps_scores = []
        for i, sym in enumerate(ctx.symbols):
            eps_val = ctx.fundamental(sym, "eps")
            eps_scores.append((eps_val / max(px_at(rb, i), 1.0)) if eps_val is not None else 0.015)
        mean_eps = sum(eps_scores) / n
        for i in range(n):
            weights[i] = max(-0.32, min(0.45, weights[i] + 3.0 * (eps_scores[i] - mean_eps)))
        return weights

    hero_spec = universe.custom_strategy("Regime Trend + StatArb + PIT L/S", adaptive_trend_pit_alpha)
    backtest = universe.backtest(hero_spec, initial_equity=1_000_000.0, benchmark="SPY")

    feed = sx.datasets.l3_equity_feed()
    l3_backtest = feed.replay(
        sx.Strategy.avellaneda_stoikov(
            risk_aversion_gamma=0.02,
            intensity_kappa=1.8,
            volatility_ticks=0.85,
            quote_lots=20,
            max_inventory_lots=140,
            hysteresis_ticks=1,
        ),
        sx.RiskPolicy.create(max_order_lots=250, max_position_lots=500),
    )

    candidates = [
        ("Adaptive Trend + PIT L/S", hero_spec),
        ("TSMOM + Carry (20d)", sx.Strategy.trend_carry(lookback_bars=20, target_annual_vol=0.16)),
        ("5-Stage Modular Pipeline", sx.Strategy.modular_pipeline(momentum_lookback=15)),
        ("Kalman Cointegrated Pairs", sx.Strategy.kalman_pairs(entry_z=1.5, exit_z=0.3)),
        ("PIT EPS Cross-Sectional", sx.Strategy.pit_factor("eps", gross_leverage=1.0)),
    ]
    tournament = universe.compare(candidates)
    walk_forward = universe.walk_forward(candidates, train_periods=252, test_periods=126)

    mandate = sx.OrderMandate.buy(
        "AAPL",
        50_000.0,
        horizon_minutes=30.0,
        slices=10,
        arrival_price=185.0,
        volatility_per_min=0.14,
    )
    execution = feed.compare_execution(
        mandate,
        [
            sx.ExecMethod.twap(),
            sx.ExecMethod.vwap(1.2),
            sx.ExecMethod.almgren_chriss(1e-4),
            sx.ExecMethod.obizhaeva_wang(0.15),
        ],
    )

    tca = sx.Tca.from_fills_csv(
        sx.datasets.file("multi_venue_fills.csv"),
        target_qty=7_500.0,
        benchmarks=(185.00, 185.02, 185.06),
    )

    return sx.version(), {
        "backtest": backtest,
        "l3-backtest": l3_backtest,
        "tournament": tournament,
        "walk-forward": walk_forward,
        "execution": execution,
        "tca": tca,
    }


def index_page(version: str) -> str:
    cards = "".join(
        f'<a class="card" href="reports/{name}.html"><picture>'
        f'<source media="(prefers-color-scheme: dark)" srcset="images/{name}-dark.png">'
        f'<img src="images/{name}-light.png" alt="{html.escape(title)}" width="{WIDTH}" height="{HEIGHT}" '
        f'loading="lazy"></picture><span class="t">{html.escape(title)}</span>'
        f'<span class="d">{html.escape(text)}</span></a>'
        for name, title, text in REPORTS
    )
    return f"""<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>Stratyx sample reports</title>
<style>
:root{{--bg:#f9f9f7;--surface:#fcfcfb;--ink:#0b0b0b;--ink2:#52514e;--ring:rgba(11,11,11,.10);--link:#1d63dc}}
@media (prefers-color-scheme:dark){{:root{{--bg:#0d0f14;--surface:#151821;--ink:#f0efec;--ink2:#a3a299;--ring:rgba(255,255,255,.10);--link:#5294ff;color-scheme:dark}}}}
*{{box-sizing:border-box}}
body{{margin:0;background:var(--bg);color:var(--ink);font:15px/1.45 system-ui,-apple-system,"Segoe UI",sans-serif}}
main{{max-width:1100px;margin:0 auto;padding:32px max(16px,env(safe-area-inset-left,0px)) 64px}}
h1{{margin:0;font-size:28px;font-weight:700;letter-spacing:-0.02em}}
p{{color:var(--ink2);max-width:72ch}}
a{{color:var(--link)}}
.grid{{display:grid;grid-template-columns:repeat(auto-fill,minmax(320px,1fr));gap:16px;margin-top:24px}}
.card{{display:flex;flex-direction:column;gap:4px;background:var(--surface);border:1px solid var(--ring);border-radius:12px;
padding:12px;text-decoration:none;color:var(--ink)}}
.card:hover,.card:focus-visible{{border-color:var(--link)}}
.card img{{width:100%;height:auto;border-radius:8px;border:1px solid var(--ring)}}
.t{{font-weight:600;margin-top:6px}}.d{{color:var(--ink2);font-size:14px}}
footer{{margin-top:40px;color:var(--ink2);font-size:13px}}
</style></head>
<body><main>
<h1>Stratyx sample reports</h1>
<p>Each report is one self-contained HTML5 + inline SVG page, built by Stratyx {html.escape(version)} from the
bundled datasets using the programs in the <a href="https://github.com/sigmafieldlabs/stratyx#readme">README</a>.</p>
<div class="grid">{cards}</div>
<footer>Stratyx provides quantitative trading, market-microstructure simulation, and execution analysis tools only. It is not investment advice.</footer>
</main></body></html>
"""


def screenshots(out: pathlib.Path) -> None:
    from playwright.sync_api import sync_playwright

    (out / "images").mkdir(exist_ok=True)
    with sync_playwright() as p:
        browser = p.chromium.launch()
        for name, _, _ in REPORTS:
            for scheme in ("light", "dark"):
                page = browser.new_page(
                    viewport={"width": WIDTH, "height": HEIGHT},
                    color_scheme=scheme,
                )
                page.goto((out / "reports" / f"{name}.html").resolve().as_uri())
                page.screenshot(path=str(out / "images" / f"{name}-{scheme}.png"))
                page.close()
        browser.close()


def main() -> int:
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    if len(args) != 1:
        print(__doc__)
        return 2
    out = pathlib.Path(args[0])
    (out / "reports").mkdir(parents=True, exist_ok=True)
    version, reports = build()
    for name, outcome in reports.items():
        (out / "reports" / f"{name}.html").write_text(outcome.to_html(), encoding="utf-8")
    (out / "index.html").write_text(index_page(version), encoding="utf-8")
    if "--screenshots" in sys.argv:
        screenshots(out)
    print(f"wrote {out}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
