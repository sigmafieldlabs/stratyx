//! Multi-section `Report` document model, 80-column ASCII desk blotters, Option B (`"Stratyx X"`)
//! inline brand lockups, and self-contained light/dark inline-SVG HTML5 tearsheets (`RP01`).

use core::fmt::Write as _;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use stratyx_analytics::{
    ImplementationShortfallBreakdown, MonthlyReturnRow, PortfolioRiskMetrics,
    underwater_drawdown_from_equity,
};

/// Standard 80-column maximum line width for terminal, notebook, and CI desk blotters.
pub const MAX_TEXT_WIDTH: usize = 80;

/// Official Option B (`"Stratyx X"` — Coupled Hyperbolic Execution & Alpha Cross) light-mode SVG lockup.
pub const LOGO_LIGHT_SVG: &str = "<svg class=\"lg-light\" xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"4 -2 545 138\" role=\"img\" aria-label=\"Stratyx\"><polygon points=\"20,16 56,62 90,82 124,98 160,114 160,18 124,52 90,70 56,92 20,114\" fill=\"#1E40AF\" fill-opacity=\"0.11\"/><path d=\"M 20 16 C 52 62, 92 98, 160 114\" fill=\"none\" stroke=\"#1E40AF\" stroke-width=\"4.8\" stroke-linecap=\"round\"/><path d=\"M 20 38 C 56 70, 96 94, 160 100\" fill=\"none\" stroke=\"#1E40AF\" stroke-width=\"2.7\" stroke-opacity=\"0.75\" stroke-linecap=\"round\"/><path d=\"M 20 114 C 60 100, 106 62, 160 16\" fill=\"none\" stroke=\"#0D9488\" stroke-width=\"4.8\" stroke-linecap=\"round\"/><path d=\"M 20 94 C 64 84, 108 54, 160 36\" fill=\"none\" stroke=\"#0D9488\" stroke-width=\"2.7\" stroke-opacity=\"0.75\" stroke-linecap=\"round\"/><line x1=\"42\" y1=\"43\" x2=\"42\" y2=\"104\" stroke=\"#1E40AF\" stroke-width=\"2.3\" stroke-opacity=\"0.55\" stroke-linecap=\"round\"/><line x1=\"90\" y1=\"56\" x2=\"90\" y2=\"86\" stroke=\"#1E40AF\" stroke-width=\"4.0\" stroke-linecap=\"round\"/><line x1=\"138\" y1=\"35\" x2=\"138\" y2=\"107\" stroke=\"#0D9488\" stroke-width=\"2.3\" stroke-opacity=\"0.55\" stroke-linecap=\"round\"/><circle cx=\"42\" cy=\"43\" r=\"4.5\" fill=\"#1E40AF\"/><circle cx=\"90\" cy=\"71\" r=\"5.0\" fill=\"#0D9488\"/><circle cx=\"138\" cy=\"35\" r=\"4.5\" fill=\"#0D9488\"/><circle cx=\"138\" cy=\"107\" r=\"4.3\" fill=\"#1E40AF\"/><text x=\"192\" y=\"96\" font-family=\"'Manrope','Inter',system-ui,-apple-system,'Segoe UI',sans-serif\" font-size=\"78\" font-weight=\"700\" letter-spacing=\"-2.2\" fill=\"#0F172A\">Strat<tspan fill=\"#1D63DC\">yx</tspan></text></svg>";

/// Official Option B (`"Stratyx X"` — Coupled Hyperbolic Execution & Alpha Cross) dark-mode SVG lockup.
pub const LOGO_DARK_SVG: &str = "<svg class=\"lg-dark\" xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"4 -2 545 138\" role=\"img\" aria-label=\"Stratyx\"><polygon points=\"20,16 56,62 90,82 124,98 160,114 160,18 124,52 90,70 56,92 20,114\" fill=\"#60A5FA\" fill-opacity=\"0.12\"/><path d=\"M 20 16 C 52 62, 92 98, 160 114\" fill=\"none\" stroke=\"#60A5FA\" stroke-width=\"4.8\" stroke-linecap=\"round\"/><path d=\"M 20 38 C 56 70, 96 94, 160 100\" fill=\"none\" stroke=\"#60A5FA\" stroke-width=\"2.7\" stroke-opacity=\"0.75\" stroke-linecap=\"round\"/><path d=\"M 20 114 C 60 100, 106 62, 160 16\" fill=\"none\" stroke=\"#2DD4BF\" stroke-width=\"4.8\" stroke-linecap=\"round\"/><path d=\"M 20 94 C 64 84, 108 54, 160 36\" fill=\"none\" stroke=\"#2DD4BF\" stroke-width=\"2.7\" stroke-opacity=\"0.75\" stroke-linecap=\"round\"/><line x1=\"42\" y1=\"43\" x2=\"42\" y2=\"104\" stroke=\"#60A5FA\" stroke-width=\"2.3\" stroke-opacity=\"0.55\" stroke-linecap=\"round\"/><line x1=\"90\" y1=\"56\" x2=\"90\" y2=\"86\" stroke=\"#60A5FA\" stroke-width=\"4.0\" stroke-linecap=\"round\"/><line x1=\"138\" y1=\"35\" x2=\"138\" y2=\"107\" stroke=\"#2DD4BF\" stroke-width=\"2.3\" stroke-opacity=\"0.55\" stroke-linecap=\"round\"/><circle cx=\"42\" cy=\"43\" r=\"4.5\" fill=\"#60A5FA\"/><circle cx=\"90\" cy=\"71\" r=\"5.0\" fill=\"#2DD4BF\"/><circle cx=\"138\" cy=\"35\" r=\"4.5\" fill=\"#2DD4BF\"/><circle cx=\"138\" cy=\"107\" r=\"4.3\" fill=\"#60A5FA\"/><text x=\"192\" y=\"96\" font-family=\"'Manrope','Inter',system-ui,-apple-system,'Segoe UI',sans-serif\" font-size=\"78\" font-weight=\"700\" letter-spacing=\"-2.2\" fill=\"#F8FAFC\">Strat<tspan fill=\"#60A5FA\">yx</tspan></text></svg>";

const PALETTE_VARS: [&str; 7] = [
    "var(--s1)",
    "var(--s2)",
    "var(--s3)",
    "var(--s4)",
    "var(--s5)",
    "var(--s6)",
    "var(--s7)",
];

/// Computes a deterministic 12-hex-character `SHA-256` provenance digest prefix.
#[must_use]
pub fn sha256_short_digest(payload: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(payload.as_bytes());
    let digest = hasher.finalize();
    let mut out = String::with_capacity(12);
    for &b in &digest[..6] {
        let _ = write!(out, "{b:02x}");
    }
    out
}

/// Visual color theme for self-contained HTML5 tearsheets.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum ReportTheme {
    /// Automatic CSS `prefers-color-scheme: light dark` adaptation.
    #[default]
    Auto,
    /// High-contrast institutional light mode.
    Light,
    /// Low-glare trading-desk dark mode.
    Dark,
}

/// Visual severity/status tone of an automated [`ReportBadge`] health check.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum BadgeTone {
    /// Positive institutional pass threshold (`teal`).
    #[default]
    Pass,
    /// Neutral informational context (`blue`).
    Info,
    /// Caution / moderate degradation (`amber`).
    Warn,
    /// Risk limit or overfitting alert (`coral`).
    Alert,
}

/// Automated LEAN-style robustness, capacity, or risk health check pill displayed under `<nav>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ReportBadge {
    /// Short check name (e.g. `"PSR Significance"`).
    pub label: String,
    /// Observed verdict value (e.g. `"99.6% (>95%)"`).
    pub value: String,
    /// Color tone.
    pub tone: BadgeTone,
}

/// Top-row Key Performance Indicator card inside a [`Report`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ReportKpi {
    /// Metric label (e.g. `"Net Sharpe"`, `"Deflated Sharpe (DSR)"`).
    pub label: String,
    /// Primary formatted metric value (e.g. `"2.48"`, `"+14.2 bps"`).
    pub value: String,
    /// Optional secondary context line (e.g. `"24 trials | PBO 4.2%"`).
    pub subvalue: Option<String>,
}

/// Named numeric series plotted inside a [`ReportChart`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ChartSeries {
    /// Legend series label.
    pub name: String,
    /// Ordered y-values.
    pub values: Vec<f64>,
}

/// Inline-SVG chart geometry supported by [`Report`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum ChartKind {
    /// Multi-series polyline trajectory (equity curves, rolling metrics, markouts).
    Line,
    /// Logarithmic Y-axis growth trajectory (`ln(y)` scaling for multi-year compounding).
    LogGrowth,
    /// Underwater percentage or dollar drawdown chart anchored at `0` with peak-valley highlight.
    Drawdown,
    /// Single-series signed vertical bars or multi-series grouped columns (calendar-year returns).
    Bar,
    /// Signed horizontal tornado bars (per-asset PnL attribution, factor/quote sensitivities).
    HorizontalBar,
    /// Cumulative cost-increasing waterfall chart (Perold 4-part Implementation Shortfall).
    Waterfall,
    /// Cumulative Gross-to-Net PnL bridge (`Gross Alpha -> Friction Steps -> Net Total PnL`).
    PnlBridge,
    /// Empirical frequency histogram with optional Gaussian curve (`series[1]`) and VaR lines (`series[2]`).
    Histogram,
    /// Signed Long (`+`) & Short (`-`) exposure area chart with Net & Gross leverage overlays.
    ExposureArea,
    /// 2D Risk-Return or In-Sample -> Out-of-Sample vector degradation scatter chart.
    Scatter,
}

/// Self-contained inline-SVG chart specification inside a [`Report`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ReportChart {
    /// Chart heading.
    pub title: String,
    /// Concise subtitle explaining units and convention.
    pub subtitle: String,
    /// Optional x-axis category, date, or point labels.
    pub x_labels: Vec<String>,
    /// Visual chart kind.
    pub kind: ChartKind,
    /// Series collection.
    pub series: Vec<ChartSeries>,
}

/// Tabular section inside a [`Report`] rendered in both 80-col ASCII and HTML5 `<table>`.
///
/// Rows with a single cell prefixed by `"__SECTION__:"` render as shaded category sub-headers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ReportTable {
    /// Section heading.
    pub title: String,
    /// Column headers.
    pub headers: Vec<String>,
    /// Row-major formatted cells.
    pub rows: Vec<Vec<String>>,
}

/// Rich layout block inside a navigable [`ReportSection`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum SectionBlock {
    /// Grid of KPI summary cards.
    Kpis(Vec<ReportKpi>),
    /// Full-width inline-SVG chart card.
    Chart(ReportChart),
    /// Side-by-side 2-up paired inline-SVG chart cards (`.two` responsive grid).
    ChartPair(Box<(ReportChart, ReportChart)>),
    /// Structured data or scorecard table.
    Table(ReportTable),
    /// `Year × Jan..Dec + YTD` OKLab color-mixed Monthly Returns Seasonality Heatmap.
    MonthlyHeatmap {
        /// Card title.
        title: String,
        /// Explanatory subtitle.
        subtitle: String,
        /// Yearly rows (`Jan..Dec` + `YTD`).
        rows: Vec<MonthlyReturnRow>,
        /// Monthly `%` of positive years across the sample (`Jan..Dec`).
        win_rates_pct: [Option<f64>; 12],
    },
    /// Diverging Long/Short `Asset × Time` portfolio weight strip.
    WeightStrip {
        /// Card title.
        title: String,
        /// Explanatory subtitle.
        subtitle: String,
        /// Asset names (`N`).
        symbols: Vec<String>,
        /// Period date/step labels (`T`).
        x_labels: Vec<String>,
        /// Row-major `T × N` signed weights.
        weights: Vec<f64>,
        /// Total periods `T`.
        n_periods: usize,
    },
    /// Institutional methodology, transaction-cost model, and `SHA-256` provenance card.
    Methodology {
        /// Card heading.
        title: String,
        /// Plain-English bullet disclosures.
        bullets: Vec<String>,
        /// Deterministic `SHA-256` input provenance digest prefix.
        digest_hex: String,
    },
}

/// Navigable thematic section inside a multi-section institutional [`Report`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ReportSection {
    /// HTML anchor slug (`id="sec-{id}"`).
    pub id: String,
    /// Short label shown in the top `<nav>` pill bar.
    pub nav_label: String,
    /// Full section heading.
    pub title: String,
    /// Section subtitle / analytical question answered.
    pub subtitle: String,
    /// Ordered visual and tabular blocks within this section.
    pub blocks: Vec<SectionBlock>,
}

/// Presentation-ready Stratyx `Report` rendering deterministically to 80-column ASCII desk
/// blotters (`Display` / [`Report::to_text`]) and self-contained light/dark inline-SVG HTML5
/// tearsheets ([`Report::to_html`]).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Report {
    /// Primary report title.
    pub title: String,
    /// Uppercase desk category kicker (e.g. `"EXECUTION & TCA"`, `"L3 MARKET MAKING"`).
    pub kicker: String,
    /// Right-aligned metadata summary (`"Instrument AAPL | Horizon 30m | Stratyx 0.1.0"`).
    pub meta: String,
    /// Summary KPI metric cards.
    pub kpis: Vec<ReportKpi>,
    /// Top-level inline-SVG charts (used by compact single-section reports).
    pub charts: Vec<ReportChart>,
    /// Top-level structured data tables.
    pub tables: Vec<ReportTable>,
    /// Optional automated robustness, risk, and capacity health check badges.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub badges: Vec<ReportBadge>,
    /// Optional multi-section tearsheet layout with `<nav>` jump pills and 2-up grids.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sections: Vec<ReportSection>,
    /// Optional provenance / SHA-256 digest summary line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provenance: Option<String>,
}

impl Report {
    /// Renders the deterministic 80-column plain-text desk blotter.
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut out = String::with_capacity(4_096);
        let heavy = "=".repeat(MAX_TEXT_WIDTH);
        let light = "-".repeat(MAX_TEXT_WIDTH);

        let _ = writeln!(out, "{heavy}");
        let _ = writeln!(
            out,
            "{}",
            clamp_80(format!("{} — {}", self.kicker, self.title))
        );
        if !self.meta.is_empty() {
            let _ = writeln!(out, "{}", clamp_80(self.meta.clone()));
        }
        if !self.badges.is_empty() {
            let badge_line = self
                .badges
                .iter()
                .map(|b| format!("{}: {}", b.label, b.value))
                .collect::<Vec<_>>()
                .join(" | ");
            let _ = writeln!(out, "{}", clamp_80(badge_line));
        }
        let _ = writeln!(out, "{heavy}");

        write_kpis_ascii(&mut out, &self.kpis);
        for tbl in &self.tables {
            write_table_ascii(&mut out, tbl, &light);
        }

        for sec in &self.sections {
            let _ = writeln!(out, "{heavy}");
            let _ = writeln!(out, "{}", clamp_80(format!("§ {}", sec.title)));
            for block in &sec.blocks {
                match block {
                    SectionBlock::Kpis(kpis) => write_kpis_ascii(&mut out, kpis),
                    SectionBlock::Table(tbl) => write_table_ascii(&mut out, tbl, &light),
                    SectionBlock::MonthlyHeatmap { title, rows, .. } => {
                        write_monthly_heatmap_ascii(&mut out, title, rows, &light);
                    }
                    SectionBlock::Methodology {
                        title,
                        bullets,
                        digest_hex,
                    } => {
                        let _ = writeln!(out, "{light}");
                        let _ = writeln!(
                            out,
                            "{}",
                            clamp_80(format!("[{title}] SHA-256:{digest_hex}"))
                        );
                        for b in bullets {
                            let _ = writeln!(out, "{}", clamp_80(format!("* {b}")));
                        }
                    }
                    SectionBlock::Chart(_)
                    | SectionBlock::ChartPair(_)
                    | SectionBlock::WeightStrip { .. } => {}
                }
            }
        }

        if let Some(prov) = &self.provenance {
            let _ = writeln!(out, "{light}");
            let _ = writeln!(out, "{}", clamp_80(prov.clone()));
        }
        let _ = writeln!(out, "{light}");
        out
    }

    /// Renders a self-contained, zero-CDN HTML5 tearsheet with automatic light/dark CSS themes.
    #[must_use]
    pub fn to_html(&self) -> String {
        self.to_html_with_theme(ReportTheme::Auto)
    }

    /// Renders the self-contained HTML5 tearsheet using explicit [`ReportTheme`].
    #[must_use]
    pub fn to_html_with_theme(&self, theme: ReportTheme) -> String {
        let scheme = match theme {
            ReportTheme::Auto => "light dark",
            ReportTheme::Light => "light",
            ReportTheme::Dark => "dark",
        };
        let html_theme_attr = match theme {
            ReportTheme::Auto => "",
            ReportTheme::Light => " data-theme=\"light\"",
            ReportTheme::Dark => " data-theme=\"dark\"",
        };
        let dark_vars = "--bg:#0d0f14;--fg:#f0efec;--ink2:#c3c2b7;--card:#151821;--muted:#908f87;\
            --border:rgba(255,255,255,.10);--grid:rgba(255,255,255,.08);--axis:rgba(255,255,255,.20);\
            --s1:#5294ff;--s2:#fb923c;--s3:#2dd4bf;--s4:#a78bfa;--s5:#f472b6;--s6:#facc15;--s7:#38bdf8;\
            --accent:#5294ff;--accent-soft:rgba(82,148,255,.14);--pos-soft:rgba(45,212,191,.16);\
            --neg-soft:rgba(248,113,113,.16);--warn-soft:rgba(251,191,36,.16);\
            --pos:#2dd4bf;--neg:#f87171;--warn:#fbbf24;--cat-bg:rgba(255,255,255,.04)";
        let dark_override = match theme {
            ReportTheme::Dark => format!(
                ":root{{{dark_vars}}}.lg-light{{display:none!important}}.lg-dark{{display:block!important}}"
            ),
            ReportTheme::Light => String::new(),
            ReportTheme::Auto => format!(
                "@media(prefers-color-scheme:dark){{:root:not([data-theme=\"light\"]){{{dark_vars}}}\
                 :root:not([data-theme=\"light\"]) .lg-light{{display:none!important}}\
                 :root:not([data-theme=\"light\"]) .lg-dark{{display:block!important}}}}\
                 :root[data-theme=\"dark\"]{{{dark_vars}}}\
                 :root[data-theme=\"dark\"] .lg-light{{display:none!important}}\
                 :root[data-theme=\"dark\"] .lg-dark{{display:block!important}}"
            ),
        };

        let mut html = String::with_capacity(32_768);
        let title = escape_html(&self.title);
        let kicker = escape_html(&self.kicker);
        let ver = env!("CARGO_PKG_VERSION");

        let _ = write!(
            html,
            "<!DOCTYPE html><html lang=\"en\"{html_theme_attr}><head><meta charset=\"utf-8\">\
             <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
             <meta name=\"color-scheme\" content=\"{scheme}\">\
             <title>{title} — Stratyx</title>\
             <style>\
             :root{{color-scheme:{scheme};--bg:#f9f9f7;--fg:#0b0b0b;--ink2:#4a4946;--card:#fcfcfb;--muted:#6d6c67;\
             --border:rgba(11,11,11,.10);--grid:#e4e3dc;--axis:#c3c2b7;\
             --s1:#1d63dc;--s2:#e05d26;--s3:#0d9488;--s4:#7c3aed;--s5:#be185d;--s6:#ca8a04;--s7:#0284c7;\
             --accent:#1d63dc;--accent-soft:rgba(29,99,220,.10);--pos-soft:rgba(13,148,136,.13);\
             --neg-soft:rgba(217,72,59,.13);--warn-soft:rgba(217,119,6,.13);\
             --pos:#0d9488;--neg:#d9483b;--warn:#b45309;--cat-bg:rgba(11,11,11,.035)}}\
             {dark_override}\
             *{{box-sizing:border-box}}html{{background:var(--bg);scroll-behavior:smooth}}\
             body{{margin:0;padding:26px 24px 56px;background:var(--bg);color:var(--fg);\
             font:14px/1.46 system-ui,-apple-system,\"Segoe UI\",sans-serif}}\
             .sx-wrap{{max-width:1060px;margin:0 auto}}\
             .sx-top{{display:flex;justify-content:space-between;align-items:flex-end;gap:20px;\
             border-bottom:1px solid var(--border);padding-bottom:14px;margin-bottom:14px}}\
             .sx-brand-col{{min-width:0}}\
             .lg-light{{display:block;height:32px;width:auto;margin-bottom:8px}}\
             .lg-dark{{display:none;height:32px;width:auto;margin-bottom:8px}}\
             h1{{margin:0;font-size:25px;font-weight:700;letter-spacing:-.022em;line-height:1.18}}\
             .sx-kicker{{margin-top:4px;font-size:11px;font-weight:650;letter-spacing:.085em;\
             text-transform:uppercase;color:var(--muted)}}\
             .sx-meta{{text-align:right;font-size:12.5px;line-height:1.5;color:var(--ink2);\
             font-variant-numeric:tabular-nums;flex-shrink:0}}\
             .sx-nav{{display:flex;gap:6px;flex-wrap:wrap;margin:0 0 12px}}\
             .sx-nav a{{color:var(--ink2);text-decoration:none;font-size:12.5px;font-weight:550;\
             padding:5px 12px;border-radius:999px;border:1px solid var(--border);background:var(--card)}}\
             .sx-nav a:hover{{color:var(--fg);border-color:var(--axis)}}\
             .sx-badges{{display:flex;flex-wrap:wrap;gap:7px;margin:0 0 14px}}\
             .sx-badge{{display:inline-flex;align-items:center;gap:6px;padding:4px 10px;border-radius:999px;\
             font-size:11.5px;font-variant-numeric:tabular-nums;border:1px solid var(--border);background:var(--card)}}\
             .sx-badge b{{font-weight:650}}\
             .sx-bdot{{width:7px;height:7px;border-radius:50%;display:inline-block;flex-shrink:0}}\
             .sx-b-pass .sx-bdot{{background:var(--pos)}}.sx-b-pass{{background:var(--pos-soft)}}\
             .sx-b-info .sx-bdot{{background:var(--s1)}}.sx-b-info{{background:var(--accent-soft)}}\
             .sx-b-warn .sx-bdot{{background:var(--warn)}}.sx-b-warn{{background:var(--warn-soft)}}\
             .sx-b-alert .sx-bdot{{background:var(--neg)}}.sx-b-alert{{background:var(--neg-soft)}}\
             .sx-kpis{{display:grid;grid-template-columns:repeat(auto-fit,minmax(162px,1fr));\
             gap:10px;margin-bottom:14px}}\
             .sx-kpi{{background:var(--card);border:1px solid var(--border);border-radius:11px;\
             padding:11px 14px;display:flex;flex-direction:column;gap:1px}}\
             .sx-lbl{{font-size:11.8px;color:var(--ink2);font-weight:520;line-height:1.26}}\
             .sx-val{{font-size:20px;font-weight:700;letter-spacing:-.02em;\
             font-variant-numeric:tabular-nums;line-height:1.24;margin-top:2px}}\
             .sx-sub{{font-size:11px;color:var(--muted);font-variant-numeric:tabular-nums;margin-top:2px}}\
             .sx-sec{{margin-top:30px}}.sx-sec:first-of-type{{margin-top:18px}}\
             .sx-sh{{margin-bottom:10px}}\
             .sx-sh h2{{margin:0;font-size:19px;font-weight:650;letter-spacing:-.015em}}\
             .sx-sh p{{margin:2px 0 0;font-size:12.8px;color:var(--ink2)}}\
             .sx-two{{display:grid;grid-template-columns:1fr 1fr;gap:12px;margin-bottom:12px}}\
             .sx-two .sx-card{{margin-bottom:0}}\
             .sx-card{{background:var(--card);border:1px solid var(--border);border-radius:12px;\
             padding:14px 17px;margin-bottom:12px;overflow:hidden}}\
             .sx-card h3,.sx-card h2{{margin:0;font-size:15px;font-weight:650;letter-spacing:-.01em}}\
             .sx-csub{{margin:2px 0 8px;font-size:12px;color:var(--muted)}}\
             .sx-legend{{display:flex;flex-wrap:wrap;gap:13px;margin:3px 0 7px;font-size:11.8px;\
             color:var(--ink2);font-variant-numeric:tabular-nums}}\
             .sx-leg-item{{display:inline-flex;align-items:center;gap:5px}}\
             .sx-sw{{display:inline-block;width:10px;height:10px;border-radius:2.5px;flex-shrink:0;\
             margin-right:6px;vertical-align:middle}}\
             .sx-leg-item .sx-sw{{margin-right:0}}\
             svg{{width:100%;height:auto;display:block}}\
             .hit{{fill:transparent}}.hit:hover{{fill:var(--fg);opacity:.04}}\
             .sx-tw{{overflow-x:auto;margin-top:6px}}\
             table{{width:100%;border-collapse:collapse;font-variant-numeric:tabular-nums;font-size:12.6px}}\
             th,td{{padding:6.5px 9px;border-bottom:1px solid var(--border);text-align:left}}\
             tbody tr:last-child td{{border-bottom:none}}\
             th{{font-size:11.5px;font-weight:620;color:var(--ink2)}}\
             th.num,td.num{{text-align:center}}\
             tr.sx-cat td{{background:var(--cat-bg);font-size:11.2px;font-weight:700;letter-spacing:.05em;\
             text-transform:uppercase;color:var(--ink2);padding:6px 9px}}\
             td.pos{{color:var(--pos);font-weight:600}}td.neg{{color:var(--neg);font-weight:600}}\
             .sx-heat{{table-layout:fixed;min-width:660px}}\
             .sx-heat th,.sx-heat td{{text-align:center;padding:6.5px 3px;font-size:11.8px}}\
             .sx-heat th{{border-bottom:none}}\
             .sx-heat td{{border:2px solid var(--card);border-radius:5px}}\
             .sx-heat th:first-child,.sx-heat td.yr{{text-align:left;font-weight:650;border:none;padding-left:4px;width:54px}}\
             .sx-heat td.ytd{{font-weight:700}}\
             .sx-heat tr.sx-hfoot td{{border:none;border-top:1px solid var(--border);color:var(--muted);font-size:11px;padding-top:7px}}\
             .sx-meth ul{{margin:7px 0 8px;padding-left:18px;color:var(--ink2);font-size:12.6px;line-height:1.55}}\
             .sx-prov{{font-size:11.5px;color:var(--muted);font-family:ui-monospace,SFMono-Regular,Menlo,monospace;margin-top:6px}}\
             .tick{{fill:var(--muted);font-size:10.5px;font-variant-numeric:tabular-nums}}\
             .bar-lbl{{fill:var(--fg);font-size:10px;font-weight:620;font-variant-numeric:tabular-nums}}\
             .pt-lbl{{fill:var(--fg);font-size:10.5px;font-weight:600}}\
             .sx-foot{{margin-top:28px;padding-top:13px;border-top:1px solid var(--border);\
             color:var(--muted);font-size:12px;display:flex;justify-content:space-between;gap:12px;flex-wrap:wrap}}\
             @media(max-width:820px){{.sx-top{{flex-direction:column;align-items:flex-start}}\
             .sx-meta{{text-align:left}}.sx-two{{grid-template-columns:1fr}}}}\
             @media print{{.sx-nav{{display:none}}body{{padding:0;background:#fff;color:#000}}\
             .sx-card,.sx-kpi{{break-inside:avoid}}}}\
             </style></head><body><main class=\"sx-wrap\">\
             <header class=\"sx-top\"><div class=\"sx-brand-col\">\
             <div class=\"sx-brand-slot\" data-sx-brand=\"1\">{LOGO_LIGHT_SVG}{LOGO_DARK_SVG}</div>\
             <h1>{title}</h1><div class=\"sx-kicker\">{kicker}</div></div>\
             <div class=\"sx-meta\">"
        );

        let mut wrote_version = false;
        if !self.meta.is_empty() {
            for part in self.meta.split(" | ") {
                if part.contains("Stratyx") {
                    wrote_version = true;
                }
                let _ = write!(html, "<div>{}</div>", escape_html(part));
            }
        }
        if !wrote_version {
            let _ = write!(html, "<div>Stratyx {}</div>", escape_html(ver));
        }
        html.push_str("</div></header>");

        if self.sections.len() >= 2 {
            html.push_str("<nav class=\"sx-nav\" aria-label=\"Report sections\">");
            for sec in &self.sections {
                let _ = write!(
                    html,
                    "<a href=\"#sec-{}\">{}</a>",
                    escape_html(&sec.id),
                    escape_html(&sec.nav_label)
                );
            }
            html.push_str("</nav>");
        }

        if !self.badges.is_empty() {
            html.push_str("<div class=\"sx-badges\">");
            for b in &self.badges {
                let cls = match b.tone {
                    BadgeTone::Pass => "sx-b-pass",
                    BadgeTone::Info => "sx-b-info",
                    BadgeTone::Warn => "sx-b-warn",
                    BadgeTone::Alert => "sx-b-alert",
                };
                let _ = write!(
                    html,
                    "<span class=\"sx-badge {cls}\"><i class=\"sx-bdot\"></i><span>{}</span><b>{}</b></span>",
                    escape_html(&b.label),
                    escape_html(&b.value)
                );
            }
            html.push_str("</div>");
        }

        render_kpis_html(&mut html, &self.kpis);

        let multi_series_count = self.charts.first().map_or(0, |c| {
            if c.series.len() > 1 {
                c.series.len()
            } else {
                0
            }
        });

        for chart in &self.charts {
            render_chart_card(&mut html, chart, false);
        }
        for (tbl_idx, tbl) in self.tables.iter().enumerate() {
            let show_swatches =
                tbl_idx == 0 && multi_series_count > 1 && tbl.rows.len() == multi_series_count;
            render_table_card(&mut html, tbl, show_swatches);
        }

        for sec in &self.sections {
            let _ = write!(
                html,
                "<section class=\"sx-sec\" id=\"sec-{}\"><div class=\"sx-sh\"><h2>{}</h2>",
                escape_html(&sec.id),
                escape_html(&sec.title)
            );
            if !sec.subtitle.is_empty() {
                let _ = write!(html, "<p>{}</p>", escape_html(&sec.subtitle));
            }
            html.push_str("</div>");

            for block in &sec.blocks {
                match block {
                    SectionBlock::Kpis(kpis) => render_kpis_html(&mut html, kpis),
                    SectionBlock::Chart(chart) => render_chart_card(&mut html, chart, false),
                    SectionBlock::ChartPair(pair) => {
                        html.push_str("<div class=\"sx-two\">");
                        render_chart_card(&mut html, &pair.0, true);
                        render_chart_card(&mut html, &pair.1, true);
                        html.push_str("</div>");
                    }
                    SectionBlock::Table(tbl) => render_table_card(&mut html, tbl, false),
                    SectionBlock::MonthlyHeatmap {
                        title,
                        subtitle,
                        rows,
                        win_rates_pct,
                    } => {
                        render_monthly_heatmap_card(
                            &mut html,
                            title,
                            subtitle,
                            rows,
                            win_rates_pct,
                        );
                    }
                    SectionBlock::WeightStrip {
                        title,
                        subtitle,
                        symbols,
                        x_labels,
                        weights,
                        n_periods,
                    } => {
                        render_weight_strip_card(
                            &mut html, title, subtitle, symbols, x_labels, weights, *n_periods,
                        );
                    }
                    SectionBlock::Methodology {
                        title,
                        bullets,
                        digest_hex,
                    } => {
                        let _ = write!(
                            html,
                            "<div class=\"sx-card sx-meth\"><h3>{}</h3><ul>",
                            escape_html(title)
                        );
                        for b in bullets {
                            let _ = write!(html, "<li>{}</li>", escape_html(b));
                        }
                        let _ = write!(
                            html,
                            "</ul><div class=\"sx-prov\">Input Provenance SHA-256: {} · Deterministic Pure-Rust Engine (Stratyx {})</div></div>",
                            escape_html(digest_hex),
                            escape_html(ver)
                        );
                    }
                }
            }
            html.push_str("</section>");
        }

        let prov_note = self
            .provenance
            .as_deref()
            .map_or_else(String::new, |p| format!("<span>{}</span>", escape_html(p)));
        let _ = write!(
            html,
            "<footer class=\"sx-foot\"><span>Stratyx {} · Quantitative trading, market-microstructure \
             simulation, and execution analysis tools only. Not investment advice.</span>{prov_note}</footer>\
             </main></body></html>",
            escape_html(ver)
        );
        html
    }
}

impl core::fmt::Display for Report {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(&self.to_text())
    }
}

fn clamp_80(line: String) -> String {
    if line.chars().count() <= MAX_TEXT_WIDTH {
        line
    } else {
        let mut s: String = line
            .chars()
            .take(MAX_TEXT_WIDTH.saturating_sub(3))
            .collect();
        s.push_str("...");
        s
    }
}

fn write_kpis_ascii(out: &mut String, kpis: &[ReportKpi]) {
    for kpi in kpis {
        let right = match &kpi.subvalue {
            Some(sub) => format!("{} ({sub})", kpi.value),
            None => kpi.value.clone(),
        };
        let right_len = right.chars().count();
        let max_left = MAX_TEXT_WIDTH.saturating_sub(right_len + 2);
        let left: String = if kpi.label.chars().count() <= max_left {
            kpi.label.clone()
        } else {
            kpi.label.chars().take(max_left).collect()
        };
        let pad = MAX_TEXT_WIDTH
            .saturating_sub(left.chars().count())
            .saturating_sub(right_len)
            .max(2);
        let _ = writeln!(
            out,
            "{}",
            clamp_80(format!("{left}{}{right}", " ".repeat(pad)))
        );
    }
}

fn write_table_ascii(out: &mut String, tbl: &ReportTable, light: &str) {
    let _ = writeln!(out, "{light}");
    let _ = writeln!(out, "{}", clamp_80(format!("[{}]", tbl.title)));
    let ncols = tbl.headers.len().max(1);
    let mut widths: Vec<usize> = tbl.headers.iter().map(|h| h.chars().count()).collect();
    for row in &tbl.rows {
        if row.len() == 1
            && let Some(first) = row.first()
            && first.starts_with("__SECTION__:")
        {
            continue;
        }
        for (c, cell) in row.iter().enumerate().take(ncols) {
            widths[c] = widths[c].max(cell.chars().count());
        }
    }
    let sep_budget = 2 * ncols.saturating_sub(1);
    let max_cells_budget = MAX_TEXT_WIDTH.saturating_sub(sep_budget);
    while widths.iter().sum::<usize>() > max_cells_budget {
        if let Some((max_idx, &max_w)) = widths.iter().enumerate().max_by_key(|&(_, &w)| w) {
            if max_w <= 1 {
                break;
            }
            widths[max_idx] -= 1;
        } else {
            break;
        }
    }
    write_ascii_row(out, &tbl.headers, &widths);
    for row in &tbl.rows {
        if row.len() == 1
            && let Some(first) = row.first()
            && let Some(cat) = first.strip_prefix("__SECTION__:")
        {
            let _ = writeln!(out, "{}", clamp_80(format!("-- {} --", cat.trim())));
            continue;
        }
        write_ascii_row(out, row, &widths);
    }
}

fn write_monthly_heatmap_ascii(
    out: &mut String,
    title: &str,
    rows: &[MonthlyReturnRow],
    light: &str,
) {
    if rows.is_empty() {
        return;
    }
    let _ = writeln!(out, "{light}");
    let _ = writeln!(out, "{}", clamp_80(format!("[{title} (%)]")));
    let _ = writeln!(
        out,
        "Year  Jan  Feb  Mar  Apr  May  Jun  Jul  Aug  Sep  Oct  Nov  Dec    YTD"
    );
    for r in rows {
        let mut line = format!("{:4}", r.year);
        for m in r.months_pct {
            match m {
                Some(v) if v.abs() >= 99.95 => {
                    let _ = write!(line, "{v:+5.0}");
                }
                Some(v) => {
                    let _ = write!(line, "{v:+5.1}");
                }
                None => line.push_str("    -"),
            }
        }
        let _ = write!(line, "{:+7.1}", r.ytd_pct);
        let _ = writeln!(out, "{}", clamp_80(line));
    }
}

fn write_ascii_row(out: &mut String, cells: &[String], widths: &[usize]) {
    let mut line = String::with_capacity(MAX_TEXT_WIDTH);
    for (idx, cell) in cells.iter().enumerate() {
        if idx > 0 {
            line.push_str("  ");
        }
        let w = widths.get(idx).copied().unwrap_or(cell.chars().count());
        let char_len = cell.chars().count();
        let rendered: String = if char_len <= w {
            cell.clone()
        } else if w > 3 {
            let mut s: String = cell.chars().take(w - 3).collect();
            s.push_str("...");
            s
        } else {
            cell.chars().take(w).collect()
        };
        let pad = w.saturating_sub(rendered.chars().count());
        line.push_str(&rendered);
        if idx + 1 < cells.len() {
            line.push_str(&" ".repeat(pad));
        }
    }
    if line.chars().count() > MAX_TEXT_WIDTH {
        line = line.chars().take(MAX_TEXT_WIDTH).collect();
    }
    out.push_str(&line);
    out.push('\n');
}

fn render_kpis_html(html: &mut String, kpis: &[ReportKpi]) {
    if kpis.is_empty() {
        return;
    }
    html.push_str("<div class=\"sx-kpis\">");
    for kpi in kpis {
        let _ = write!(
            html,
            "<div class=\"sx-kpi\"><span class=\"sx-lbl\">{}</span><strong class=\"sx-val\">{}</strong>",
            escape_html(&kpi.label),
            escape_html(&kpi.value)
        );
        if let Some(sub) = &kpi.subvalue {
            let _ = write!(html, "<span class=\"sx-sub\">{}</span>", escape_html(sub));
        }
        html.push_str("</div>");
    }
    html.push_str("</div>");
}

fn render_table_card(html: &mut String, tbl: &ReportTable, show_swatches: bool) {
    let data_rows: Vec<&Vec<String>> = tbl
        .rows
        .iter()
        .filter(|r| !(r.len() == 1 && r[0].starts_with("__SECTION__:")))
        .collect();
    let col_numeric: Vec<bool> = (0..tbl.headers.len())
        .map(|c| is_numeric_column(&data_rows, c))
        .collect();

    let _ = write!(
        html,
        "<div class=\"sx-card\"><h3>{}</h3><div class=\"sx-tw\"><table>",
        escape_html(&tbl.title)
    );
    let ncols = tbl.headers.len();
    if (2..=4).contains(&ncols) && col_numeric.iter().skip(1).all(|&b| b) {
        let first_pct = match ncols {
            2 => 58_usize,
            3 => 44_usize,
            _ => 37_usize,
        };
        let rem_each = (100 - first_pct) / (ncols - 1);
        let _ = write!(html, "<colgroup><col style=\"width:{first_pct}%\">");
        for _ in 1..ncols {
            let _ = write!(html, "<col style=\"width:{rem_each}%\">");
        }
        html.push_str("</colgroup>");
    }
    html.push_str("<thead><tr>");
    for (c, h) in tbl.headers.iter().enumerate() {
        if col_numeric.get(c).copied().unwrap_or(false) {
            let _ = write!(html, "<th class=\"num\">{}</th>", escape_html(h));
        } else {
            let _ = write!(html, "<th>{}</th>", escape_html(h));
        }
    }
    html.push_str("</tr></thead><tbody>");
    for (r_idx, row) in tbl.rows.iter().enumerate() {
        if row.len() == 1
            && let Some(cat) = row[0].strip_prefix("__SECTION__:")
        {
            let _ = write!(
                html,
                "<tr class=\"sx-cat\"><td colspan=\"{}\">{}</td></tr>",
                tbl.headers.len().max(1),
                escape_html(cat.trim())
            );
            continue;
        }
        html.push_str("<tr>");
        for (c_idx, cell) in row.iter().enumerate() {
            let is_num = col_numeric.get(c_idx).copied().unwrap_or(false);
            if is_num {
                html.push_str("<td class=\"num\">");
            } else {
                html.push_str("<td>");
            }
            if c_idx == 0 && show_swatches {
                let color = PALETTE_VARS[r_idx % PALETTE_VARS.len()];
                let _ = write!(
                    html,
                    "<span class=\"sx-sw\" style=\"background:{color}\"></span>"
                );
            }
            html.push_str(&escape_html(cell));
            html.push_str("</td>");
        }
        html.push_str("</tr>");
    }
    html.push_str("</tbody></table></div></div>");
}

fn render_monthly_heatmap_card(
    html: &mut String,
    title: &str,
    subtitle: &str,
    rows: &[MonthlyReturnRow],
    win_rates_pct: &[Option<f64>; 12],
) {
    if rows.is_empty() {
        return;
    }
    let mut max_abs = 3.0_f64;
    for r in rows {
        for v in r.months_pct.into_iter().flatten() {
            max_abs = max_abs.max(v.abs());
        }
    }
    let months = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let _ = write!(
        html,
        "<div class=\"sx-card\"><h3>{}</h3><div class=\"sx-csub\">{}</div>\
         <div class=\"sx-tw\"><table class=\"sx-heat\"><thead><tr><th style=\"text-align:left\">Year</th>",
        escape_html(title),
        escape_html(subtitle)
    );
    for m in months {
        let _ = write!(html, "<th>{m}</th>");
    }
    html.push_str("<th>YTD</th></tr></thead><tbody>");

    for r in rows {
        let _ = write!(html, "<tr><td class=\"yr\">{}</td>", r.year);
        for cell in r.months_pct {
            match cell {
                Some(pct) => {
                    let intensity = ((pct.abs() / max_abs).clamp(0.06, 1.0) * 52.0).round() as i32;
                    let hue = if pct >= 0.0 {
                        "var(--pos)"
                    } else {
                        "var(--neg)"
                    };
                    let sign = if pct < -0.005 {
                        "−"
                    } else if pct > 0.005 {
                        "+"
                    } else {
                        ""
                    };
                    let _ = write!(
                        html,
                        "<td style=\"background:color-mix(in oklab,{hue} {intensity}%,var(--card))\">{sign}{:.1}%</td>",
                        pct.abs()
                    );
                }
                None => html.push_str("<td style=\"color:var(--muted)\">—</td>"),
            }
        }
        let ytd_hue = if r.ytd_pct >= 0.0 {
            "var(--pos)"
        } else {
            "var(--neg)"
        };
        let ytd_int = ((r.ytd_pct.abs() / (max_abs * 2.4)).clamp(0.10, 1.0) * 56.0).round() as i32;
        let ytd_sign = if r.ytd_pct < -0.005 { "−" } else { "+" };
        let _ = write!(
            html,
            "<td class=\"ytd\" style=\"background:color-mix(in oklab,{ytd_hue} {ytd_int}%,var(--card))\">{ytd_sign}{:.1}%</td></tr>",
            r.ytd_pct.abs()
        );
    }

    if win_rates_pct.iter().any(Option::is_some) {
        html.push_str("<tr class=\"sx-hfoot\"><td class=\"yr\">Win %</td>");
        for wr in win_rates_pct {
            match wr {
                Some(p) => {
                    let _ = write!(html, "<td>{p:.0}%</td>");
                }
                None => html.push_str("<td>—</td>"),
            }
        }
        html.push_str("<td></td></tr>");
    }

    html.push_str("</tbody></table></div></div>");
}

fn render_weight_strip_card(
    html: &mut String,
    title: &str,
    subtitle: &str,
    symbols: &[String],
    x_labels: &[String],
    weights: &[f64],
    n_periods: usize,
) {
    let n_assets = symbols.len();
    if n_assets == 0 || n_periods == 0 || weights.len() < n_periods * n_assets {
        return;
    }
    let _ = write!(
        html,
        "<div class=\"sx-card\"><h3>{}</h3><div class=\"sx-csub\">{}</div>",
        escape_html(title),
        escape_html(subtitle)
    );
    html.push_str(
        "<div class=\"sx-legend\">\
         <span class=\"sx-leg-item\"><span class=\"sx-sw\" style=\"background:var(--neg)\"></span>Short Weight (&lt; 0%)</span>\
         <span class=\"sx-leg-item\"><span class=\"sx-sw\" style=\"background:var(--grid)\"></span>Flat (0%)</span>\
         <span class=\"sx-leg-item\"><span class=\"sx-sw\" style=\"background:var(--pos)\"></span>Long Weight (&gt; 0%)</span>\
         </div>",
    );

    let cols = n_periods.min(72);
    let pad_l = 66.0_f64;
    let pad_r = 16.0_f64;
    let pad_t = 8.0_f64;
    let row_h = 24.0_f64;
    let pad_b = 24.0_f64;
    let w = 920.0_f64;
    let h = pad_t + (n_assets as f64) * row_h + pad_b;
    let plot_w = w - pad_l - pad_r;
    let cell_w = plot_w / (cols as f64);

    let mut max_w = 0.20_f64;
    for &val in weights {
        if val.is_finite() {
            max_w = max_w.max(val.abs());
        }
    }

    let _ = write!(
        html,
        "<svg viewBox=\"0 0 {w:.0} {h:.0}\" role=\"img\" aria-label=\"{}\">",
        escape_html(title)
    );

    for (a_idx, sym) in symbols.iter().enumerate() {
        let ry = pad_t + (a_idx as f64) * row_h;
        let _ = write!(
            html,
            "<text class=\"tick\" x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"end\" font-weight=\"600\">{}</text>",
            pad_l - 8.0,
            ry + row_h * 0.66,
            escape_html(sym)
        );
        for c in 0..cols {
            let t0 = (c * n_periods) / cols;
            let t1 = (((c + 1) * n_periods) / cols).max(t0 + 1).min(n_periods);
            let mut sum_w = 0.0_f64;
            for t in t0..t1 {
                sum_w += weights[t * n_assets + a_idx];
            }
            let mean_w = sum_w / ((t1 - t0) as f64);
            let cx = pad_l + (c as f64) * cell_w;
            let op = (mean_w.abs() / max_w).clamp(0.0, 1.0) * 0.88;
            let fill = if mean_w > 1e-4 {
                "var(--pos)"
            } else if mean_w < -1e-4 {
                "var(--neg)"
            } else {
                "var(--grid)"
            };
            let fill_op = if mean_w.abs() <= 1e-4 {
                0.35
            } else {
                op.max(0.10)
            };
            let dt = x_labels.get(t0).map_or("", String::as_str);
            let _ = write!(
                html,
                "<rect x=\"{:.1}\" y=\"{:.1}\" width=\"{:.1}\" height=\"{:.1}\" rx=\"2\" fill=\"{fill}\" fill-opacity=\"{fill_op:.2}\">\
                 <title>{} · {}: {:+.1}%</title></rect>",
                cx + 0.6,
                ry + 2.0,
                (cell_w - 1.2).max(1.5),
                row_h - 4.0,
                escape_html(dt),
                escape_html(sym),
                mean_w * 100.0
            );
        }
    }

    render_x_labels(html, x_labels, n_periods, true, pad_l, plot_w, h);
    html.push_str("</svg></div>");
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AxisUnit {
    Currency,
    Percent,
    Bps,
    Plain,
}

fn infer_axis_unit(title: &str, subtitle: &str) -> AxisUnit {
    let t = title.to_ascii_lowercase();
    let s = subtitle.to_ascii_lowercase();
    if t.contains("($)") || s.contains("($)") || s.contains("quote currency") {
        AxisUnit::Currency
    } else if t.contains("(%)") || t.contains("drawdown") && !t.contains("($)") {
        AxisUnit::Percent
    } else if t.contains("(bps)") || s.contains("basis points") {
        AxisUnit::Bps
    } else {
        AxisUnit::Plain
    }
}

fn series_stroke_style(name: &str, idx: usize) -> (&'static str, &'static str, f64) {
    let lower = name.to_ascii_lowercase();
    if lower.contains("benchmark") || lower == "spy" || lower.contains("1/n") {
        ("var(--ink2)", "4,3", 1.85)
    } else if lower.contains("gross") {
        ("var(--s3)", "5,3", 1.95)
    } else {
        (
            PALETTE_VARS[idx % PALETTE_VARS.len()],
            "",
            if idx == 0 { 2.35 } else { 1.95 },
        )
    }
}

fn nice_ticks(min_raw: f64, max_raw: f64, target_steps: usize) -> (f64, f64, Vec<f64>, f64) {
    let (mut lo, mut hi) = if min_raw.is_finite() && max_raw.is_finite() {
        (min_raw.min(max_raw), min_raw.max(max_raw))
    } else {
        (0.0, 1.0)
    };
    if (hi - lo).abs() < 1e-12 {
        let pad = if hi.abs() > 1e-9 {
            hi.abs() * 0.05
        } else {
            1.0
        };
        lo -= pad;
        hi += pad;
    }
    let span = hi - lo;
    let n = target_steps.max(2) as f64;
    let mut step = libm::pow(10.0, libm::floor(libm::log10(span / n)));
    for mult in [1.0, 2.0, 2.5, 5.0, 10.0] {
        if span / (step * mult) <= n {
            step *= mult;
            break;
        }
    }
    let start = (lo / step + 1e-9).floor() * step;
    let end = (hi / step - 1e-9).ceil() * step;
    let count = ((end - start) / step).round().clamp(1.0, 10.0) as usize;
    let ticks: Vec<f64> = (0..=count)
        .map(|k| {
            let v = start + (k as f64) * step;
            if v.abs() < step * 1e-9 { 0.0 } else { v }
        })
        .collect();
    let out_lo = ticks.first().copied().unwrap_or(lo).min(lo);
    let out_hi = ticks.last().copied().unwrap_or(hi).max(hi);
    (out_lo, out_hi, ticks, step)
}

fn format_axis_tick(val: f64, step: f64, unit: AxisUnit) -> String {
    let abs = val.abs();
    let sign = if val < -1e-12 { "−" } else { "" };
    match unit {
        AxisUnit::Currency => {
            if abs >= 1_000_000.0 {
                let m = abs / 1_000_000.0;
                if step >= 100_000.0 {
                    format!("{sign}${m:.2}M")
                } else {
                    format!("{sign}${m:.3}M")
                }
            } else if abs >= 10_000.0 {
                format!("{sign}${:.1}K", abs / 1_000.0)
            } else if step >= 1.0 {
                format!("{sign}${abs:.0}")
            } else {
                format!("{sign}${abs:.2}")
            }
        }
        AxisUnit::Percent => {
            if step >= 1.0 {
                format!("{sign}{abs:.0}%")
            } else if step >= 0.1 {
                format!("{sign}{abs:.1}%")
            } else {
                format!("{sign}{abs:.2}%")
            }
        }
        AxisUnit::Bps => {
            if step >= 1.0 {
                format!("{sign}{abs:.0} bp")
            } else {
                format!("{sign}{abs:.1} bp")
            }
        }
        AxisUnit::Plain => {
            if abs >= 1_000_000.0 {
                format!("{sign}{:.2}M", abs / 1_000_000.0)
            } else if abs >= 10_000.0 {
                format!("{sign}{:.1}K", abs / 1_000.0)
            } else if step >= 1.0 {
                format!("{sign}{abs:.0}")
            } else if step >= 0.1 {
                format!("{sign}{abs:.1}")
            } else {
                format!("{sign}{abs:.2}")
            }
        }
    }
}

fn looks_single_numeric_token(token: &str) -> bool {
    let mut s = token.trim();
    if s.is_empty() || s == "—" || s == "-" || s == "–" {
        return false;
    }
    if let Some((head, _)) = s.split_once('(') {
        let h = head.trim();
        if !h.is_empty() {
            s = h;
        }
    }
    let bytes = s.as_bytes();
    if bytes.len() >= 7
        && bytes[0].is_ascii_digit()
        && bytes[1].is_ascii_digit()
        && s.chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '-' | ':' | '.' | ' '))
    {
        return true;
    }
    s = s.trim_start_matches([
        '<', '>', '≈', '+', '-', '−', '$', '€', '£', '¥', '±', '#', ' ',
    ]);
    s = s.trim_start_matches(['+', '-', '−', '$', '#', ' ']);
    for suffix in [
        "bps/yr", "x/yr", "lots", "bars", "days", "fills", "races", "Net", "bps", "bp", "ns", "x",
        "%", "B", "M", "K",
    ] {
        if let Some(stripped) = s.strip_suffix(suffix) {
            s = stripped.trim();
        }
    }
    let cleaned = s.replace(['−', ','], "");
    !cleaned.is_empty() && cleaned.parse::<f64>().is_ok()
}

fn looks_numeric_value(cell: &str) -> bool {
    let t = cell.trim();
    if t.is_empty() || matches!(t, "—" | "-" | "–") {
        return false;
    }
    if let Some((d0, d1)) = t.split_once("..") {
        return looks_single_numeric_token(d0) && looks_single_numeric_token(d1);
    }
    if t.contains(" / ") {
        return t
            .split(" / ")
            .all(|part| !part.trim().is_empty() && looks_single_numeric_token(part));
    }
    looks_single_numeric_token(t)
}

fn is_numeric_column(rows: &[&Vec<String>], col_idx: usize) -> bool {
    if col_idx == 0 || rows.is_empty() {
        return false;
    }
    let mut non_placeholder = 0_usize;
    let mut quant_count = 0_usize;
    for row in rows {
        let Some(cell) = row.get(col_idx) else {
            return false;
        };
        let t = cell.trim();
        if t.is_empty()
            || matches!(
                t,
                "—" | "-" | "–" | "N/A" | "Ongoing" | "Buy & Hold" | "No fills"
            )
        {
            continue;
        }
        non_placeholder += 1;
        if looks_numeric_value(t) {
            quant_count += 1;
        }
    }
    non_placeholder > 0 && quant_count * 2 >= non_placeholder
}

fn render_chart_card(html: &mut String, chart: &ReportChart, compact_pair: bool) {
    let _ = write!(
        html,
        "<div class=\"sx-card\"><h3>{}</h3><div class=\"sx-csub\">{}</div>",
        escape_html(&chart.title),
        escape_html(&chart.subtitle)
    );
    let unit = infer_axis_unit(&chart.title, &chart.subtitle);

    let visible_series: Vec<(usize, &ChartSeries)> = chart
        .series
        .iter()
        .enumerate()
        .filter(|(_, s)| !s.name.starts_with("__"))
        .collect();

    if visible_series.len() > 1
        && !matches!(
            chart.kind,
            ChartKind::Scatter | ChartKind::Histogram | ChartKind::HorizontalBar
        )
    {
        html.push_str("<div class=\"sx-legend\">");
        for &(idx, s) in &visible_series {
            let (color, _, _) = series_stroke_style(&s.name, idx);
            let _ = write!(
                html,
                "<span class=\"sx-leg-item\"><span class=\"sx-sw\" style=\"background:{color}\"></span>{}</span>",
                escape_html(&s.name)
            );
        }
        html.push_str("</div>");
    } else if matches!(chart.kind, ChartKind::Histogram) && chart.series.len() >= 2 {
        html.push_str(
            "<div class=\"sx-legend\">\
             <span class=\"sx-leg-item\"><span class=\"sx-sw\" style=\"background:var(--s1)\"></span>Empirical Returns</span>\
             <span class=\"sx-leg-item\"><span class=\"sx-sw\" style=\"background:var(--s2)\"></span>Matched Normal Bell Curve</span>\
             <span class=\"sx-leg-item\"><span class=\"sx-sw\" style=\"background:var(--neg)\"></span>Tail VaR / CVaR Quantiles</span>\
             </div>",
        );
    }

    let w = if compact_pair { 456.0_f64 } else { 920.0_f64 };
    let h = if matches!(chart.kind, ChartKind::HorizontalBar) {
        let rows = chart.series.first().map_or(4, |s| s.values.len().max(3));
        (rows as f64) * 28.0 + 44.0
    } else if compact_pair {
        220.0_f64
    } else {
        232.0_f64
    };
    let pad_l = if matches!(chart.kind, ChartKind::HorizontalBar) {
        76.0_f64
    } else {
        64.0_f64
    };
    let pad_r = if compact_pair { 16.0_f64 } else { 20.0_f64 };
    let pad_t = 14.0_f64;
    let pad_b = 27.0_f64;
    let plot_w = w - pad_l - pad_r;
    let plot_h = h - pad_t - pad_b;

    let _ = write!(
        html,
        "<svg viewBox=\"0 0 {w:.0} {h:.0}\" role=\"img\" aria-label=\"{}\">",
        escape_html(&chart.title)
    );

    match chart.kind {
        ChartKind::Line | ChartKind::Drawdown => {
            render_line_or_drawdown_svg(
                html,
                chart,
                matches!(chart.kind, ChartKind::Drawdown),
                unit,
                (w, h, pad_l, pad_r, pad_t, plot_w, plot_h),
                compact_pair,
            );
        }
        ChartKind::LogGrowth => {
            render_log_growth_svg(
                html,
                chart,
                unit,
                (w, h, pad_l, pad_r, pad_t, plot_w, plot_h),
                compact_pair,
            );
        }
        ChartKind::Bar => {
            render_bar_or_grouped_svg(
                html,
                chart,
                unit,
                (w, h, pad_l, pad_r, pad_t, plot_w, plot_h),
            );
        }
        ChartKind::HorizontalBar => {
            render_horizontal_bar_svg(
                html,
                chart,
                unit,
                (w, h, pad_l, pad_r, pad_t, plot_w, plot_h),
            );
        }
        ChartKind::Waterfall | ChartKind::PnlBridge => {
            render_waterfall_or_bridge_svg(
                html,
                chart,
                matches!(chart.kind, ChartKind::PnlBridge),
                unit,
                (w, h, pad_l, pad_r, pad_t, plot_w, plot_h),
            );
        }
        ChartKind::Histogram => {
            render_histogram_svg(html, chart, (w, h, pad_l, pad_r, pad_t, plot_w, plot_h));
        }
        ChartKind::ExposureArea => {
            render_exposure_area_svg(
                html,
                chart,
                (w, h, pad_l, pad_r, pad_t, plot_w, plot_h),
                compact_pair,
            );
        }
        ChartKind::Scatter => {
            render_scatter_svg(html, chart, (w, h, pad_l, pad_r, pad_t, plot_w, plot_h));
        }
    }

    html.push_str("</svg></div>");
}

fn downsample_xy(n: usize, values: &[f64], max_buckets: usize) -> Vec<(usize, f64)> {
    let len = values.len();
    if len <= max_buckets * 2 + 2 || max_buckets < 8 {
        return values.iter().copied().enumerate().collect();
    }
    let mut out = Vec::with_capacity(max_buckets * 2 + 2);
    out.push((0, values[0]));
    let inner = len - 2;
    for b in 0..max_buckets {
        let s = 1 + (b * inner) / max_buckets;
        let e = (1 + ((b + 1) * inner) / max_buckets).min(len - 1);
        if s >= e {
            continue;
        }
        let mut min_i = s;
        let mut max_i = s;
        for (idx, &v) in values.iter().enumerate().take(e).skip(s) {
            let min_tol = values[min_i].abs().max(1.0) * 1e-11;
            let max_tol = values[max_i].abs().max(1.0) * 1e-11;
            if v < values[min_i] - min_tol {
                min_i = idx;
            }
            if v > values[max_i] + max_tol {
                max_i = idx;
            }
        }
        if min_i == max_i {
            out.push((min_i, values[min_i]));
        } else if min_i < max_i {
            out.push((min_i, values[min_i]));
            out.push((max_i, values[max_i]));
        } else {
            out.push((max_i, values[max_i]));
            out.push((min_i, values[min_i]));
        }
    }
    out.push((len - 1, values[len - 1]));
    let _ = n;
    out
}

fn render_line_or_drawdown_svg(
    html: &mut String,
    chart: &ReportChart,
    force_drawdown: bool,
    unit: AxisUnit,
    geom: (f64, f64, f64, f64, f64, f64, f64),
    compact_pair: bool,
) {
    let (w, h, pad_l, pad_r, pad_t, plot_w, plot_h) = geom;
    let mut min_v = f64::INFINITY;
    let mut max_v = f64::NEG_INFINITY;
    let mut max_len = 0_usize;
    for s in &chart.series {
        if !s.name.starts_with("__REF__:") {
            max_len = max_len.max(s.values.len());
        }
        for &v in &s.values {
            if v.is_finite() {
                min_v = min_v.min(v);
                max_v = max_v.max(v);
            }
        }
    }
    if !min_v.is_finite() || !max_v.is_finite() {
        min_v = 0.0;
        max_v = 1.0;
    }
    let is_drawdown = force_drawdown || (max_v <= 1e-9 && min_v < 0.0);
    if is_drawdown {
        max_v = 0.0;
    }
    let (lo, hi, ticks, step) = nice_ticks(min_v, max_v, 4);
    let span = (hi - lo).max(1e-12);

    for &tv in &ticks {
        let gy = pad_t + ((hi - tv) / span) * plot_h;
        let stroke = if tv.abs() < 1e-12 {
            "var(--axis)"
        } else {
            "var(--grid)"
        };
        let _ = write!(
            html,
            "<line x1=\"{pad_l:.1}\" y1=\"{gy:.1}\" x2=\"{:.1}\" y2=\"{gy:.1}\" stroke=\"{stroke}\" stroke-width=\"1\"/>\
             <text class=\"tick\" x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"end\">{}</text>",
            w - pad_r,
            pad_l - 8.0,
            gy + 3.5,
            escape_html(&format_axis_tick(tv, step, unit))
        );
    }

    // Optional horizontal threshold lines (`__REF__:Label`)
    for s in &chart.series {
        if let Some(ref_lbl) = s.name.strip_prefix("__REF__:")
            && let Some(&rv) = s.values.first()
            && rv >= lo
            && rv <= hi
        {
            let ry = pad_t + ((hi - rv) / span) * plot_h;
            let _ = write!(
                html,
                "<line x1=\"{pad_l:.1}\" y1=\"{ry:.1}\" x2=\"{:.1}\" y2=\"{ry:.1}\" stroke=\"var(--axis)\" stroke-dasharray=\"3,3\" stroke-width=\"1\"/>",
                w - pad_r
            );
            if !ref_lbl.is_empty() {
                let _ = write!(
                    html,
                    "<text class=\"tick\" x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"end\">{}</text>",
                    w - pad_r - 2.0,
                    ry - 3.0,
                    escape_html(ref_lbl)
                );
            }
        }
    }

    let data_series: Vec<&ChartSeries> = chart
        .series
        .iter()
        .filter(|s| !s.name.starts_with("__REF__:"))
        .collect();

    if let Some(first) = data_series.first()
        && first.values.len() >= 2
        && (is_drawdown || data_series.len() == 1)
    {
        let denom = (first.values.len() - 1) as f64;
        let base_y = if is_drawdown {
            pad_t + ((hi - 0.0) / span).clamp(0.0, 1.0) * plot_h
        } else {
            pad_t + plot_h
        };
        let dec = downsample_xy(first.values.len(), &first.values, 120);
        let mut area = format!("{pad_l:.1},{base_y:.1}");
        for &(i, val) in &dec {
            let x = pad_l + (i as f64 / denom) * plot_w;
            let y = pad_t + ((hi - val) / span).clamp(0.0, 1.0) * plot_h;
            let _ = write!(area, " {x:.1},{y:.1}");
        }
        let _ = write!(area, " {:.1},{base_y:.1}", pad_l + plot_w);
        let fill_var = if is_drawdown {
            "var(--neg-soft)"
        } else {
            "var(--accent-soft)"
        };
        let _ = write!(html, "<polygon fill=\"{fill_var}\" points=\"{area}\"/>");
    }

    for (s_idx, s) in data_series.iter().enumerate() {
        if s.values.is_empty() {
            continue;
        }
        let (mut color, dash, width) = series_stroke_style(&s.name, s_idx);
        if is_drawdown && s_idx == 0 {
            color = "var(--neg)";
        }
        let denom = (s.values.len().saturating_sub(1)).max(1) as f64;
        let dec = downsample_xy(
            s.values.len(),
            &s.values,
            if compact_pair { 90 } else { 130 },
        );
        let mut pts = String::with_capacity(dec.len() * 14);
        for (k, &(i, val)) in dec.iter().enumerate() {
            if k > 0 {
                pts.push(' ');
            }
            let x = pad_l + (i as f64 / denom) * plot_w;
            let y = pad_t + ((hi - val) / span).clamp(0.0, 1.0) * plot_h;
            let _ = write!(pts, "{x:.1},{y:.1}");
        }
        let dash_attr = if dash.is_empty() {
            String::new()
        } else {
            format!(" stroke-dasharray=\"{dash}\"")
        };
        let _ = write!(
            html,
            "<polyline fill=\"none\" stroke=\"{color}\" stroke-width=\"{width:.2}\"{dash_attr} stroke-linecap=\"round\" stroke-linejoin=\"round\" points=\"{pts}\"/>"
        );

        // Highlight deepest trough on primary drawdown series
        if is_drawdown
            && s_idx == 0
            && let Some((min_i, &min_val)) = s
                .values
                .iter()
                .enumerate()
                .min_by(|a, b| a.1.total_cmp(b.1))
            && min_val < -0.01
        {
            let vx = pad_l + (min_i as f64 / denom) * plot_w;
            let vy = pad_t + ((hi - min_val) / span).clamp(0.0, 1.0) * plot_h;
            let _ = write!(
                html,
                "<circle cx=\"{vx:.1}\" cy=\"{vy:.1}\" r=\"3.5\" fill=\"var(--neg)\"><title>Max Trough: {min_val:.2}%</title></circle>"
            );
        }
    }

    // Hover callout bands (up to 48 slices)
    if max_len >= 2 {
        let bands = max_len.min(48);
        let bw = plot_w / (bands as f64);
        for b in 0..bands {
            let idx = (b * (max_len - 1)) / (bands - 1).max(1);
            let bx = pad_l + (b as f64) * bw;
            let mut tip = chart
                .x_labels
                .get(idx)
                .cloned()
                .unwrap_or_else(|| format!("t={idx}"));
            for s in &data_series {
                if let Some(&v) = s.values.get(idx) {
                    let _ = write!(
                        tip,
                        " · {}: {}",
                        s.name,
                        format_axis_tick(v, step * 0.1, unit)
                    );
                }
            }
            let _ = write!(
                html,
                "<rect class=\"hit\" x=\"{bx:.1}\" y=\"{pad_t:.1}\" width=\"{bw:.1}\" height=\"{plot_h:.1}\"><title>{}</title></rect>",
                escape_html(&tip)
            );
        }
    }

    render_x_labels_compact(
        html,
        &chart.x_labels,
        max_len,
        true,
        pad_l,
        plot_w,
        h,
        compact_pair,
    );
}

fn render_log_growth_svg(
    html: &mut String,
    chart: &ReportChart,
    unit: AxisUnit,
    geom: (f64, f64, f64, f64, f64, f64, f64),
    compact_pair: bool,
) {
    let (w, h, pad_l, pad_r, pad_t, plot_w, plot_h) = geom;
    let mut min_pos = f64::INFINITY;
    let mut max_pos = f64::NEG_INFINITY;
    let mut max_len = 0_usize;
    for s in &chart.series {
        max_len = max_len.max(s.values.len());
        for &v in &s.values {
            if v.is_finite() && v > 1e-6 {
                min_pos = min_pos.min(v);
                max_pos = max_pos.max(v);
            }
        }
    }
    if !min_pos.is_finite() || !max_pos.is_finite() {
        min_pos = 100.0;
        max_pos = 150.0;
    }
    let ln_lo = libm::log(min_pos * 0.96);
    let ln_hi = libm::log((max_pos * 1.04).max(min_pos * 1.05));
    let ln_span = (ln_hi - ln_lo).max(1e-6);

    for k in 0..=4 {
        let frac = (k as f64) / 4.0;
        let ln_v = ln_lo + frac * ln_span;
        let raw_v = libm::exp(ln_v);
        let gy = pad_t + (1.0 - frac) * plot_h;
        let _ = write!(
            html,
            "<line x1=\"{pad_l:.1}\" y1=\"{gy:.1}\" x2=\"{:.1}\" y2=\"{gy:.1}\" stroke=\"var(--grid)\" stroke-width=\"1\"/>\
             <text class=\"tick\" x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"end\">{}</text>",
            w - pad_r,
            pad_l - 8.0,
            gy + 3.5,
            escape_html(&format_axis_tick(raw_v, raw_v * 0.05, unit))
        );
    }

    for (s_idx, s) in chart.series.iter().enumerate() {
        if s.values.is_empty() {
            continue;
        }
        let (color, dash, width) = series_stroke_style(&s.name, s_idx);
        let denom = (s.values.len().saturating_sub(1)).max(1) as f64;
        let dec = downsample_xy(
            s.values.len(),
            &s.values,
            if compact_pair { 90 } else { 130 },
        );
        let mut pts = String::with_capacity(dec.len() * 14);
        for (k, &(i, val)) in dec.iter().enumerate() {
            if k > 0 {
                pts.push(' ');
            }
            let x = pad_l + (i as f64 / denom) * plot_w;
            let lv = libm::log(val.max(min_pos * 0.5));
            let y = pad_t + ((ln_hi - lv) / ln_span).clamp(0.0, 1.0) * plot_h;
            let _ = write!(pts, "{x:.1},{y:.1}");
        }
        let dash_attr = if dash.is_empty() {
            String::new()
        } else {
            format!(" stroke-dasharray=\"{dash}\"")
        };
        let _ = write!(
            html,
            "<polyline fill=\"none\" stroke=\"{color}\" stroke-width=\"{width:.2}\"{dash_attr} stroke-linecap=\"round\" stroke-linejoin=\"round\" points=\"{pts}\"/>"
        );
    }

    render_x_labels_compact(
        html,
        &chart.x_labels,
        max_len,
        true,
        pad_l,
        plot_w,
        h,
        compact_pair,
    );
}

fn render_bar_or_grouped_svg(
    html: &mut String,
    chart: &ReportChart,
    unit: AxisUnit,
    geom: (f64, f64, f64, f64, f64, f64, f64),
) {
    let (w, h, pad_l, pad_r, pad_t, plot_w, plot_h) = geom;
    if chart.series.is_empty() {
        return;
    }
    let n_groups = chart
        .series
        .iter()
        .map(|s| s.values.len())
        .max()
        .unwrap_or(0);
    if n_groups == 0 {
        return;
    }
    let mut min_v = 0.0_f64;
    let mut max_v = 0.0_f64;
    for s in &chart.series {
        for &v in &s.values {
            if v.is_finite() {
                min_v = min_v.min(v);
                max_v = max_v.max(v);
            }
        }
    }
    let (lo, hi, ticks, step) = nice_ticks(min_v, max_v, 4);
    let span = (hi - lo).max(1e-12);

    for &tv in &ticks {
        let gy = pad_t + ((hi - tv) / span) * plot_h;
        let _ = write!(
            html,
            "<line x1=\"{pad_l:.1}\" y1=\"{gy:.1}\" x2=\"{:.1}\" y2=\"{gy:.1}\" stroke=\"var(--grid)\" stroke-width=\"1\"/>\
             <text class=\"tick\" x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"end\">{}</text>",
            w - pad_r,
            pad_l - 8.0,
            gy + 3.5,
            escape_html(&format_axis_tick(tv, step, unit))
        );
    }

    let zero_y = pad_t + ((hi - 0.0) / span).clamp(0.0, 1.0) * plot_h;
    let _ = write!(
        html,
        "<line x1=\"{pad_l:.1}\" y1=\"{zero_y:.1}\" x2=\"{:.1}\" y2=\"{zero_y:.1}\" stroke=\"var(--axis)\" stroke-width=\"1\"/>",
        w - pad_r
    );

    let n_series = chart.series.len();
    let slot_w = plot_w / (n_groups as f64);
    if n_series == 1 {
        let vals = &chart.series[0].values;
        let bar_w = (slot_w * 0.56).clamp(6.0, 52.0);
        for (i, &val) in vals.iter().enumerate() {
            let cx = pad_l + (i as f64 + 0.5) * slot_w;
            let bx = cx - 0.5 * bar_w;
            let vy = pad_t + ((hi - val) / span).clamp(0.0, 1.0) * plot_h;
            let top = vy.min(zero_y);
            let bh = (vy - zero_y).abs().max(2.0);
            let fill = if val >= 0.0 {
                "var(--pos)"
            } else {
                "var(--neg)"
            };
            let lbl = chart.x_labels.get(i).map_or("", String::as_str);
            let _ = write!(
                html,
                "<rect x=\"{bx:.1}\" y=\"{top:.1}\" width=\"{bar_w:.1}\" height=\"{bh:.1}\" rx=\"3\" fill=\"{fill}\"><title>{}: {:+.2}</title></rect>",
                escape_html(lbl),
                val
            );
        }
    } else {
        let cluster_w = (slot_w * 0.74).clamp(14.0, 96.0);
        let gap = 2.5_f64;
        let bar_w = ((cluster_w - gap * ((n_series - 1) as f64)) / (n_series as f64)).max(4.0);
        for g in 0..n_groups {
            let start_x = pad_l + (g as f64 + 0.5) * slot_w - 0.5 * cluster_w;
            let grp_lbl = chart.x_labels.get(g).map_or("", String::as_str);
            for (s_idx, s) in chart.series.iter().enumerate() {
                let val = s.values.get(g).copied().unwrap_or(0.0);
                let bx = start_x + (s_idx as f64) * (bar_w + gap);
                let vy = pad_t + ((hi - val) / span).clamp(0.0, 1.0) * plot_h;
                let top = vy.min(zero_y);
                let bh = (vy - zero_y).abs().max(2.0);
                let (fill, _, _) = series_stroke_style(&s.name, s_idx);
                let _ = write!(
                    html,
                    "<rect x=\"{bx:.1}\" y=\"{top:.1}\" width=\"{bar_w:.1}\" height=\"{bh:.1}\" rx=\"2.5\" fill=\"{fill}\"><title>{} ({}): {:+.2}%</title></rect>",
                    escape_html(&s.name),
                    escape_html(grp_lbl),
                    val
                );
            }
        }
    }
    render_x_labels(html, &chart.x_labels, n_groups, false, pad_l, plot_w, h);
}

fn render_horizontal_bar_svg(
    html: &mut String,
    chart: &ReportChart,
    unit: AxisUnit,
    geom: (f64, f64, f64, f64, f64, f64, f64),
) {
    let (w, _h, pad_l, pad_r, pad_t, plot_w, plot_h) = geom;
    let Some(first) = chart.series.first() else {
        return;
    };
    if first.values.is_empty() {
        return;
    }
    let vals = &first.values;
    let min_v = vals.iter().copied().fold(0.0_f64, f64::min);
    let max_v = vals.iter().copied().fold(0.0_f64, f64::max);
    let (lo, hi, ticks, step) = nice_ticks(min_v * 1.12, max_v * 1.12, 4);
    let span = (hi - lo).max(1e-12);

    for &tv in &ticks {
        let gx = pad_l + ((tv - lo) / span) * plot_w;
        let anchor = if gx >= w - pad_r - 14.0 {
            "end"
        } else {
            "middle"
        };
        let _ = write!(
            html,
            "<line x1=\"{gx:.1}\" y1=\"{pad_t:.1}\" x2=\"{gx:.1}\" y2=\"{:.1}\" stroke=\"var(--grid)\" stroke-width=\"1\"/>\
             <text class=\"tick\" x=\"{gx:.1}\" y=\"{:.1}\" text-anchor=\"{anchor}\">{}</text>",
            pad_t + plot_h,
            pad_t + plot_h + 16.0,
            escape_html(&format_axis_tick(tv, step, unit))
        );
    }

    let zero_x = pad_l + ((0.0 - lo) / span).clamp(0.0, 1.0) * plot_w;
    let _ = write!(
        html,
        "<line x1=\"{zero_x:.1}\" y1=\"{pad_t:.1}\" x2=\"{zero_x:.1}\" y2=\"{:.1}\" stroke=\"var(--axis)\" stroke-width=\"1\"/>",
        pad_t + plot_h
    );

    let row_h = plot_h / (vals.len() as f64);
    let bar_h = (row_h * 0.56).clamp(10.0, 20.0);
    for (i, &val) in vals.iter().enumerate() {
        let cy = pad_t + (i as f64 + 0.5) * row_h;
        let vx = pad_l + ((val - lo) / span).clamp(0.0, 1.0) * plot_w;
        let left = vx.min(zero_x);
        let bw = (vx - zero_x).abs().max(2.0);
        let fill = if val >= 0.0 {
            "var(--pos)"
        } else {
            "var(--neg)"
        };
        let lbl = chart.x_labels.get(i).map_or("", String::as_str);
        let val_txt = format_axis_tick(val, step * 0.25, unit);
        let (tx, anchor) = if val >= 0.0 {
            ((left + bw + 5.0).min(w - pad_r - 2.0), "start")
        } else {
            ((left - 5.0).max(pad_l + 2.0), "end")
        };
        let _ = write!(
            html,
            "<text class=\"tick\" x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"end\" font-weight=\"600\">{}</text>\
             <rect x=\"{left:.1}\" y=\"{:.1}\" width=\"{bw:.1}\" height=\"{bar_h:.1}\" rx=\"3\" fill=\"{fill}\"><title>{}: {}</title></rect>\
             <text class=\"bar-lbl\" x=\"{tx:.1}\" y=\"{:.1}\" text-anchor=\"{anchor}\">{}</text>",
            pad_l - 8.0,
            cy + 3.5,
            escape_html(lbl),
            cy - 0.5 * bar_h,
            escape_html(lbl),
            escape_html(&val_txt),
            cy + 3.5,
            escape_html(&val_txt)
        );
    }
}

fn render_waterfall_or_bridge_svg(
    html: &mut String,
    chart: &ReportChart,
    is_pnl_bridge: bool,
    unit: AxisUnit,
    geom: (f64, f64, f64, f64, f64, f64, f64),
) {
    let (w, h, pad_l, pad_r, pad_t, plot_w, plot_h) = geom;
    let Some(first) = chart.series.first() else {
        return;
    };
    if first.values.is_empty() {
        return;
    }
    let vals = &first.values;
    let mut bars: Vec<(String, f64, f64, f64, bool)> = Vec::with_capacity(vals.len() + 1);
    let mut running = 0.0_f64;
    let mut min_v = 0.0_f64;
    let mut max_v = 0.0_f64;
    for (i, &delta) in vals.iter().enumerate() {
        let start = running;
        let end = running + delta;
        min_v = min_v.min(start).min(end);
        max_v = max_v.max(start).max(end);
        let lbl = chart
            .x_labels
            .get(i)
            .cloned()
            .unwrap_or_else(|| format!("Step {}", i + 1));
        bars.push((lbl, start, end, delta, false));
        running = end;
    }
    let total_lbl = if is_pnl_bridge {
        chart
            .x_labels
            .get(vals.len())
            .cloned()
            .unwrap_or_else(|| String::from("Net PnL"))
    } else {
        String::from("Total IS")
    };
    bars.push((total_lbl, 0.0, running, running, true));
    min_v = min_v.min(running);
    max_v = max_v.max(running);

    let (lo, hi, ticks, step) = nice_ticks(min_v, max_v * 1.08, 4);
    let span = (hi - lo).max(1e-12);
    for &tv in &ticks {
        let gy = pad_t + ((hi - tv) / span) * plot_h;
        let _ = write!(
            html,
            "<line x1=\"{pad_l:.1}\" y1=\"{gy:.1}\" x2=\"{:.1}\" y2=\"{gy:.1}\" stroke=\"var(--grid)\" stroke-width=\"1\"/>\
             <text class=\"tick\" x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"end\">{}</text>",
            w - pad_r,
            pad_l - 8.0,
            gy + 3.5,
            escape_html(&format_axis_tick(tv, step, unit))
        );
    }

    let zero_y = pad_t + ((hi - 0.0) / span).clamp(0.0, 1.0) * plot_h;
    let _ = write!(
        html,
        "<line x1=\"{pad_l:.1}\" y1=\"{zero_y:.1}\" x2=\"{:.1}\" y2=\"{zero_y:.1}\" stroke=\"var(--axis)\" stroke-width=\"1\"/>",
        w - pad_r
    );

    let slot_w = plot_w / (bars.len() as f64);
    let bar_w = (slot_w * 0.56).clamp(10.0, 56.0);
    for (i, (lbl, start, end, delta, is_total)) in bars.iter().enumerate() {
        let cx = pad_l + (i as f64 + 0.5) * slot_w;
        let bx = cx - 0.5 * bar_w;
        let y_start = pad_t + ((hi - *start) / span).clamp(0.0, 1.0) * plot_h;
        let y_end = pad_t + ((hi - *end) / span).clamp(0.0, 1.0) * plot_h;
        let top = y_start.min(y_end);
        let bh = (y_start - y_end).abs().max(2.0);
        let fill = if *is_total {
            "var(--s1)"
        } else if is_pnl_bridge {
            if *delta >= 0.0 {
                "var(--pos)"
            } else {
                "var(--neg)"
            }
        } else if *delta <= 0.0 {
            "var(--pos)"
        } else {
            "var(--neg)"
        };

        if !*is_total && i + 1 < bars.len() {
            let next_cx = pad_l + ((i + 1) as f64 + 0.5) * slot_w;
            let _ = write!(
                html,
                "<line x1=\"{:.1}\" y1=\"{y_end:.1}\" x2=\"{:.1}\" y2=\"{y_end:.1}\" stroke=\"var(--axis)\" stroke-dasharray=\"3,3\"/>",
                bx + bar_w,
                next_cx - 0.5 * bar_w
            );
        }
        let val_lbl = format_axis_tick(*delta, step * 0.2, unit);
        let lbl_y = (top - 4.0).max(pad_t + 8.0);
        let _ = write!(
            html,
            "<rect x=\"{bx:.1}\" y=\"{top:.1}\" width=\"{bar_w:.1}\" height=\"{bh:.1}\" rx=\"3\" fill=\"{fill}\"><title>{}: {}</title></rect>\
             <text class=\"bar-lbl\" x=\"{cx:.1}\" y=\"{lbl_y:.1}\" text-anchor=\"middle\">{}</text>\
             <text class=\"tick\" x=\"{cx:.1}\" y=\"{:.1}\" text-anchor=\"middle\">{}</text>",
            escape_html(lbl),
            escape_html(&val_lbl),
            escape_html(&val_lbl),
            h - 7.0,
            escape_html(lbl)
        );
    }
}

fn render_histogram_svg(
    html: &mut String,
    chart: &ReportChart,
    geom: (f64, f64, f64, f64, f64, f64, f64),
) {
    let (w, h, pad_l, pad_r, pad_t, plot_w, plot_h) = geom;
    let Some(counts_series) = chart.series.first() else {
        return;
    };
    let counts = &counts_series.values;
    if counts.is_empty() {
        return;
    }
    let mut max_c = counts.iter().copied().fold(1.0_f64, f64::max);
    if let Some(norm) = chart.series.get(1) {
        for &v in &norm.values {
            max_c = max_c.max(v);
        }
    }
    let (_lo, hi, ticks, step) = nice_ticks(0.0, max_c * 1.08, 4);
    let span = hi.max(1.0);

    for &tv in &ticks {
        if tv < 0.0 {
            continue;
        }
        let gy = pad_t + ((hi - tv) / span) * plot_h;
        let _ = write!(
            html,
            "<line x1=\"{pad_l:.1}\" y1=\"{gy:.1}\" x2=\"{:.1}\" y2=\"{gy:.1}\" stroke=\"var(--grid)\" stroke-width=\"1\"/>\
             <text class=\"tick\" x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"end\">{}</text>",
            w - pad_r,
            pad_l - 8.0,
            gy + 3.5,
            escape_html(&format_axis_tick(tv, step.max(1.0), AxisUnit::Plain))
        );
    }

    let n_bins = counts.len();
    let slot_w = plot_w / (n_bins as f64);
    let bar_w = (slot_w - 1.5).max(2.0);
    let base_y = pad_t + plot_h;

    let centers: Vec<f64> = chart
        .x_labels
        .iter()
        .map(|s| s.trim_end_matches('%').parse::<f64>().unwrap_or(0.0))
        .collect();
    let x_min = centers.first().copied().unwrap_or(-2.0);
    let x_max = centers.last().copied().unwrap_or(2.0);
    let x_span = (x_max - x_min).max(1e-6);

    for (i, &cnt) in counts.iter().enumerate() {
        let bx = pad_l + (i as f64) * slot_w + 0.75;
        let bh = ((cnt / span) * plot_h).clamp(0.0, plot_h);
        let top = base_y - bh;
        let c_val = centers.get(i).copied().unwrap_or(0.0);
        let fill = if c_val < 0.0 {
            "var(--s1)"
        } else {
            "var(--pos)"
        };
        let _ = write!(
            html,
            "<rect x=\"{bx:.1}\" y=\"{top:.1}\" width=\"{bar_w:.1}\" height=\"{bh:.1}\" rx=\"1.5\" fill=\"{fill}\" fill-opacity=\"0.72\">\
             <title>Bin {:+.2}%: {:.0} obs</title></rect>",
            c_val, cnt
        );
    }

    // Smooth Normal bell-curve overlay (`series[1]`)
    if let Some(norm) = chart.series.get(1)
        && norm.values.len() == n_bins
    {
        let mut pts = String::with_capacity(n_bins * 14);
        for (i, &nv) in norm.values.iter().enumerate() {
            if i > 0 {
                pts.push(' ');
            }
            let cx = pad_l + (i as f64 + 0.5) * slot_w;
            let cy = base_y - ((nv / span) * plot_h).clamp(0.0, plot_h);
            let _ = write!(pts, "{cx:.1},{cy:.1}");
        }
        let _ = write!(
            html,
            "<polyline fill=\"none\" stroke=\"var(--s2)\" stroke-width=\"2.1\" stroke-linecap=\"round\" points=\"{pts}\"/>"
        );
    }

    // Tail VaR / CVaR or CSCV λ=0 vertical marker lines (`series[2]`)
    if let Some(markers) = chart.series.get(2)
        && centers.len() >= 2
    {
        let names: Vec<&str> = markers.name.split('|').collect();
        for (m_idx, &mv) in markers.values.iter().enumerate() {
            let frac = ((mv - x_min) / x_span).clamp(0.02, 0.98);
            let mx = pad_l + (0.5 * slot_w) + frac * (plot_w - slot_w);
            let lbl = names.get(m_idx).copied().unwrap_or("VaR");
            let ty = pad_t + 11.0 + (m_idx as f64) * 12.5;
            let (tx, anchor) = if frac > 0.62 {
                (mx - 4.0, "end")
            } else {
                (mx + 3.5, "start")
            };
            let _ = write!(
                html,
                "<line x1=\"{mx:.1}\" y1=\"{pad_t:.1}\" x2=\"{mx:.1}\" y2=\"{base_y:.1}\" stroke=\"var(--neg)\" stroke-width=\"1.4\" stroke-dasharray=\"3,3\"/>\
                 <text class=\"bar-lbl\" x=\"{tx:.1}\" y=\"{ty:.1}\" text-anchor=\"{anchor}\" fill=\"var(--neg)\">{}</text>",
                escape_html(lbl)
            );
        }
    }

    render_x_labels_compact(html, &chart.x_labels, n_bins, false, pad_l, plot_w, h, true);
}

fn render_exposure_area_svg(
    html: &mut String,
    chart: &ReportChart,
    geom: (f64, f64, f64, f64, f64, f64, f64),
    compact_pair: bool,
) {
    let (w, h, pad_l, pad_r, pad_t, plot_w, plot_h) = geom;
    let mut min_v = 0.0_f64;
    let mut max_v = 1.0_f64;
    let mut max_len = 0_usize;
    for s in &chart.series {
        max_len = max_len.max(s.values.len());
        for &v in &s.values {
            if v.is_finite() {
                min_v = min_v.min(v);
                max_v = max_v.max(v);
            }
        }
    }
    let (lo, hi, ticks, step) = nice_ticks(min_v, max_v, 4);
    let span = (hi - lo).max(1e-12);
    let unit = infer_axis_unit(&chart.title, &chart.subtitle);

    for &tv in &ticks {
        let gy = pad_t + ((hi - tv) / span) * plot_h;
        let stroke = if tv.abs() < 1e-12 {
            "var(--axis)"
        } else {
            "var(--grid)"
        };
        let _ = write!(
            html,
            "<line x1=\"{pad_l:.1}\" y1=\"{gy:.1}\" x2=\"{:.1}\" y2=\"{gy:.1}\" stroke=\"{stroke}\" stroke-width=\"1\"/>\
             <text class=\"tick\" x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"end\">{}</text>",
            w - pad_r,
            pad_l - 8.0,
            gy + 3.5,
            escape_html(&format_axis_tick(tv, step, unit))
        );
    }

    let zero_y = pad_t + ((hi - 0.0) / span).clamp(0.0, 1.0) * plot_h;

    // Area fill for Long (`series[0]`) and Short (`series[1]`)
    for (idx, fill_var) in [(0_usize, "var(--pos-soft)"), (1_usize, "var(--neg-soft)")] {
        if let Some(s) = chart.series.get(idx)
            && s.values.len() >= 2
        {
            let denom = (s.values.len() - 1) as f64;
            let dec = downsample_xy(
                s.values.len(),
                &s.values,
                if compact_pair { 80 } else { 120 },
            );
            let mut area = format!("{pad_l:.1},{zero_y:.1}");
            for &(i, v) in &dec {
                let x = pad_l + (i as f64 / denom) * plot_w;
                let y = pad_t + ((hi - v) / span).clamp(0.0, 1.0) * plot_h;
                let _ = write!(area, " {x:.1},{y:.1}");
            }
            let _ = write!(area, " {:.1},{zero_y:.1}", pad_l + plot_w);
            let _ = write!(html, "<polygon fill=\"{fill_var}\" points=\"{area}\"/>");
        }
    }

    let styles = [
        ("var(--pos)", "", 1.7),
        ("var(--neg)", "", 1.7),
        ("var(--s1)", "", 2.2),
        ("var(--s2)", "4,3", 1.8),
    ];
    for (idx, s) in chart.series.iter().enumerate() {
        if s.values.len() < 2 {
            continue;
        }
        let (color, dash, width) = styles.get(idx).copied().unwrap_or(("var(--s3)", "", 1.8));
        let denom = (s.values.len() - 1) as f64;
        let dec = downsample_xy(
            s.values.len(),
            &s.values,
            if compact_pair { 80 } else { 120 },
        );
        let mut pts = String::with_capacity(dec.len() * 14);
        for (k, &(i, v)) in dec.iter().enumerate() {
            if k > 0 {
                pts.push(' ');
            }
            let x = pad_l + (i as f64 / denom) * plot_w;
            let y = pad_t + ((hi - v) / span).clamp(0.0, 1.0) * plot_h;
            let _ = write!(pts, "{x:.1},{y:.1}");
        }
        let dash_attr = if dash.is_empty() {
            String::new()
        } else {
            format!(" stroke-dasharray=\"{dash}\"")
        };
        let _ = write!(
            html,
            "<polyline fill=\"none\" stroke=\"{color}\" stroke-width=\"{width:.1}\"{dash_attr} points=\"{pts}\"/>"
        );
    }

    render_x_labels_compact(
        html,
        &chart.x_labels,
        max_len,
        true,
        pad_l,
        plot_w,
        h,
        compact_pair,
    );
}

fn render_scatter_svg(
    html: &mut String,
    chart: &ReportChart,
    geom: (f64, f64, f64, f64, f64, f64, f64),
) {
    let (w, h, pad_l, pad_r, pad_t, plot_w, plot_h) = geom;
    if chart.series.len() < 2 {
        return;
    }
    let is_vector_mode = chart.series.len() >= 4;
    let xs1 = &chart.series[0].values;
    let ys1 = &chart.series[1].values;
    let n = xs1.len().min(ys1.len());
    if n == 0 {
        return;
    }

    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for (&x, &y) in xs1.iter().zip(ys1.iter()) {
        min_x = min_x.min(x);
        max_x = max_x.max(x);
        min_y = min_y.min(y);
        max_y = max_y.max(y);
    }
    if is_vector_mode {
        for (&x, &y) in chart.series[2]
            .values
            .iter()
            .zip(chart.series[3].values.iter())
        {
            min_x = min_x.min(x);
            max_x = max_x.max(x);
            min_y = min_y.min(y);
            max_y = max_y.max(y);
        }
    }
    let (x_lo, x_hi, x_ticks, x_step) = nice_ticks(min_x * 0.92, max_x * 1.08, 4);
    let (y_lo, y_hi, y_ticks, y_step) = nice_ticks(min_y.min(0.0), max_y * 1.08, 4);
    let x_span = (x_hi - x_lo).max(1e-12);
    let y_span = (y_hi - y_lo).max(1e-12);

    let y_unit = if chart.series[1].name.contains('%') {
        AxisUnit::Percent
    } else {
        AxisUnit::Plain
    };
    let x_unit = if chart.series[0].name.contains('%') {
        AxisUnit::Percent
    } else {
        AxisUnit::Plain
    };

    for &tv in &y_ticks {
        let gy = pad_t + ((y_hi - tv) / y_span) * plot_h;
        let _ = write!(
            html,
            "<line x1=\"{pad_l:.1}\" y1=\"{gy:.1}\" x2=\"{:.1}\" y2=\"{gy:.1}\" stroke=\"var(--grid)\" stroke-width=\"1\"/>\
             <text class=\"tick\" x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"end\">{}</text>",
            w - pad_r,
            pad_l - 8.0,
            gy + 3.5,
            escape_html(&format_axis_tick(tv, y_step, y_unit))
        );
    }
    for &tv in &x_ticks {
        let gx = pad_l + ((tv - x_lo) / x_span) * plot_w;
        let anchor = if gx >= w - pad_r - 14.0 {
            "end"
        } else {
            "middle"
        };
        let _ = write!(
            html,
            "<line x1=\"{gx:.1}\" y1=\"{pad_t:.1}\" x2=\"{gx:.1}\" y2=\"{:.1}\" stroke=\"var(--grid)\" stroke-width=\"1\"/>\
             <text class=\"tick\" x=\"{gx:.1}\" y=\"{:.1}\" text-anchor=\"{anchor}\">{}</text>",
            pad_t + plot_h,
            h - 7.0,
            escape_html(&format_axis_tick(tv, x_step, x_unit))
        );
    }

    let mut placed_boxes: Vec<(f64, f64, f64, f64)> = Vec::new();
    for i in 0..n {
        let color = PALETTE_VARS[i % PALETTE_VARS.len()];
        let lbl = chart
            .x_labels
            .get(i)
            .cloned()
            .unwrap_or_else(|| format!("#{}", i + 1));
        let px1 = pad_l + ((xs1[i] - x_lo) / x_span).clamp(0.0, 1.0) * plot_w;
        let py1 = pad_t + ((y_hi - ys1[i]) / y_span).clamp(0.0, 1.0) * plot_h;

        let (target_x, target_y) = if is_vector_mode {
            let ox = chart.series[2].values.get(i).copied().unwrap_or(xs1[i]);
            let oy = chart.series[3].values.get(i).copied().unwrap_or(ys1[i]);
            let px2 = pad_l + ((ox - x_lo) / x_span).clamp(0.0, 1.0) * plot_w;
            let py2 = pad_t + ((y_hi - oy) / y_span).clamp(0.0, 1.0) * plot_h;
            let _ = write!(
                html,
                "<line x1=\"{px1:.1}\" y1=\"{py1:.1}\" x2=\"{px2:.1}\" y2=\"{py2:.1}\" stroke=\"{color}\" stroke-width=\"1.6\" stroke-dasharray=\"3,3\"/>\
                 <circle cx=\"{px1:.1}\" cy=\"{py1:.1}\" r=\"4.5\" fill=\"var(--card)\" stroke=\"{color}\" stroke-width=\"2\"><title>{} (In-Sample): ({:.2}, {:.2})</title></circle>\
                 <circle cx=\"{px2:.1}\" cy=\"{py2:.1}\" r=\"5.0\" fill=\"{color}\"><title>{} (Out-of-Sample): ({:.2}, {:.2})</title></circle>",
                escape_html(&lbl),
                xs1[i],
                ys1[i],
                escape_html(&lbl),
                ox,
                oy
            );
            placed_boxes.push((px1 - 6.0, py1 - 6.0, px1 + 6.0, py1 + 6.0));
            placed_boxes.push((px2 - 6.0, py2 - 6.0, px2 + 6.0, py2 + 6.0));
            (px2, py2)
        } else {
            let _ = write!(
                html,
                "<circle cx=\"{px1:.1}\" cy=\"{py1:.1}\" r=\"5.2\" fill=\"{color}\"><title>{}: ({:.2}, {:.2})</title></circle>",
                escape_html(&lbl),
                xs1[i],
                ys1[i]
            );
            placed_boxes.push((px1 - 6.0, py1 - 6.0, px1 + 6.0, py1 + 6.0));
            (px1, py1)
        };

        // Non-overlapping smart label placement
        let text_w = (lbl.chars().count() as f64) * 6.0;
        for (dx, dy, anchor) in [
            (8.0, 3.5, "start"),
            (-8.0, 3.5, "end"),
            (0.0, -8.5, "middle"),
            (0.0, 14.5, "middle"),
        ] {
            let lx = target_x + dx;
            let ly = target_y + dy;
            let bx0 = match anchor {
                "start" => lx,
                "end" => lx - text_w,
                _ => lx - 0.5 * text_w,
            };
            let bx1 = bx0 + text_w;
            let by0 = ly - 9.0;
            let by1 = ly + 2.0;
            let inside =
                bx0 >= pad_l && bx1 <= (w - pad_r) && by0 >= pad_t && by1 <= (pad_t + plot_h);
            let clear = placed_boxes
                .iter()
                .all(|b| bx1 <= b.0 || bx0 >= b.2 || by1 <= b.1 || by0 >= b.3);
            if inside && clear {
                placed_boxes.push((bx0, by0, bx1, by1));
                let _ = write!(
                    html,
                    "<text class=\"pt-lbl\" x=\"{lx:.1}\" y=\"{ly:.1}\" text-anchor=\"{anchor}\">{}</text>",
                    escape_html(&lbl)
                );
                break;
            }
        }
    }
}

fn render_x_labels(
    html: &mut String,
    labels: &[String],
    n_points: usize,
    is_line: bool,
    pad_l: f64,
    plot_w: f64,
    h: f64,
) {
    render_x_labels_compact(html, labels, n_points, is_line, pad_l, plot_w, h, false);
}

#[allow(clippy::too_many_arguments)]
fn render_x_labels_compact(
    html: &mut String,
    labels: &[String],
    n_points: usize,
    is_line: bool,
    pad_l: f64,
    plot_w: f64,
    h: f64,
    compact: bool,
) {
    let max_ticks = if compact { 4 } else { 7 };
    if !labels.is_empty() {
        let n = labels.len();
        if is_line && n > 2 {
            let max_chars = labels.iter().map(|s| s.chars().count()).max().unwrap_or(6);
            let min_gap_px = (max_chars as f64) * 5.8 + 16.0;
            let fit_intervals = ((plot_w / min_gap_px).floor() as usize).max(1);
            let tick_count = (fit_intervals + 1).clamp(2, max_ticks).min(n);
            let denom = (n - 1) as f64;
            for k in 0..tick_count {
                let i = (k * (n - 1)) / (tick_count - 1);
                let x = pad_l + (i as f64 / denom) * plot_w;
                let anchor = if k == 0 && n > 10 {
                    "start"
                } else if k + 1 == tick_count && n > 10 {
                    "end"
                } else {
                    "middle"
                };
                let _ = write!(
                    html,
                    "<text class=\"tick\" x=\"{x:.1}\" y=\"{:.1}\" text-anchor=\"{anchor}\">{}</text>",
                    h - 7.0,
                    escape_html(&labels[i])
                );
            }
        } else {
            let denom = (n.saturating_sub(1)).max(1) as f64;
            let stride = n.div_ceil(max_ticks).max(1);
            for (i, lbl) in labels.iter().enumerate() {
                let show = n <= max_ticks + 2 || i % stride == 0;
                if show {
                    let x = if is_line {
                        pad_l + (i as f64 / denom) * plot_w
                    } else {
                        pad_l + (i as f64 + 0.5) * (plot_w / (n as f64))
                    };
                    let _ = write!(
                        html,
                        "<text class=\"tick\" x=\"{x:.1}\" y=\"{:.1}\" text-anchor=\"middle\">{}</text>",
                        h - 7.0,
                        escape_html(lbl)
                    );
                }
            }
        }
    } else if is_line && n_points >= 2 {
        let denom = (n_points - 1) as f64;
        let stride = n_points.div_ceil(max_ticks).max(1);
        for i in 0..n_points {
            if i % stride == 0 || i + 1 == n_points {
                let x = pad_l + (i as f64 / denom) * plot_w;
                let _ = write!(
                    html,
                    "<text class=\"tick\" x=\"{x:.1}\" y=\"{:.1}\" text-anchor=\"middle\">t={i}</text>",
                    h - 7.0
                );
            }
        }
    }
}

/// Compact summary payload retained for lightweight JSON tearsheet rendering.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct TearsheetSummary {
    /// Strategy or execution mandate title.
    pub title: String,
    /// Annualized net Sharpe Ratio.
    pub sharpe_ratio: f64,
    /// Deflated Sharpe Ratio (`DSR` probability in `[0, 1]`).
    pub deflated_sharpe_prob: f64,
    /// Maximum peak-to-trough drawdown percentage (`>= 0.0`).
    pub max_drawdown_pct: f64,
    /// Total executed fills count.
    pub fill_count: u64,
    /// Optional Perold 4-part Implementation Shortfall TCA breakdown.
    pub tca: Option<ImplementationShortfallBreakdown>,
    /// Optional institutional tail-risk and downside analytics (`Sortino`, `Calmar`, `Omega`, `CVaR`).
    #[serde(default)]
    pub risk_metrics: Option<PortfolioRiskMetrics>,
    /// Equity curve points normalized to `100.0` at inception for inline SVG sparkline rendering.
    pub equity_curve: Vec<f64>,
}

impl TearsheetSummary {
    /// Lifts this [`TearsheetSummary`] into a full structured [`Report`].
    #[must_use]
    pub fn to_report(&self) -> Report {
        let mut kpis = vec![
            ReportKpi {
                label: String::from("Net Sharpe Ratio"),
                value: format!("{:.2}", self.sharpe_ratio),
                subvalue: None,
            },
            ReportKpi {
                label: String::from("Deflated Sharpe (DSR)"),
                value: format!("{:.1}%", self.deflated_sharpe_prob * 100.0),
                subvalue: None,
            },
            ReportKpi {
                label: String::from("Max Drawdown"),
                value: format!("{:.2}%", self.max_drawdown_pct),
                subvalue: None,
            },
            ReportKpi {
                label: String::from("Executed Fills"),
                value: self.fill_count.to_string(),
                subvalue: None,
            },
        ];
        let mut charts = vec![ReportChart {
            title: String::from("Cumulative Strategy Equity"),
            subtitle: String::from("Indexed to 100.0 at inception (net of fees & market impact)"),
            x_labels: Vec::new(),
            kind: ChartKind::Line,
            series: vec![ChartSeries {
                name: String::from("Net Equity"),
                values: self.equity_curve.clone(),
            }],
        }];
        if self.equity_curve.len() >= 2 {
            charts.push(ReportChart {
                title: String::from("Underwater Drawdown Curve (%)"),
                subtitle: String::from("Peak-to-trough percentage excursion over replay horizon"),
                x_labels: Vec::new(),
                kind: ChartKind::Drawdown,
                series: vec![ChartSeries {
                    name: String::from("Drawdown (%)"),
                    values: underwater_drawdown_from_equity(&self.equity_curve),
                }],
            });
        }
        let mut tables = Vec::new();

        if let Some(rm) = &self.risk_metrics {
            tables.push(ReportTable {
                title: String::from("Institutional Risk & Tail-VaR Breakdown"),
                headers: vec![String::from("Metric"), String::from("Value")],
                rows: vec![
                    vec![
                        String::from("Sortino Ratio"),
                        format!("{:.2}", rm.sortino_ratio),
                    ],
                    vec![
                        String::from("Calmar Ratio"),
                        format!("{:.2}", rm.calmar_ratio),
                    ],
                    vec![
                        String::from("Omega Ratio"),
                        format!("{:.2}", rm.omega_ratio),
                    ],
                    vec![
                        String::from("Profit Factor / Win Rate"),
                        format!("{:.2} / {:.1}%", rm.profit_factor, rm.win_rate * 100.0),
                    ],
                    vec![
                        String::from("95% Historical VaR / CVaR"),
                        format!(
                            "{:.2}% / {:.2}%",
                            rm.historical_var_95 * 100.0,
                            rm.historical_cvar_95 * 100.0
                        ),
                    ],
                    vec![
                        String::from("99% Cornish-Fisher Tail VaR"),
                        format!("{:.2}%", rm.cornish_fisher_var_99 * 100.0),
                    ],
                ],
            });
        }

        if let Some(tca) = &self.tca {
            kpis.push(ReportKpi {
                label: String::from("TCA Shortfall"),
                value: format!("{:+.2} bps", tca.total_shortfall_bps),
                subvalue: Some(format!("${:+.2}", tca.total_shortfall_cash)),
            });
            charts.push(ReportChart {
                title: String::from("Perold Implementation Shortfall Attribution ($)"),
                subtitle: String::from("Component cost contribution in quote currency"),
                x_labels: vec![
                    String::from("Delay"),
                    String::from("Impact"),
                    String::from("Opportunity"),
                    String::from("Fees"),
                ],
                kind: ChartKind::Waterfall,
                series: vec![ChartSeries {
                    name: String::from("Shortfall"),
                    values: vec![
                        tca.delay_cost_cash,
                        tca.execution_impact_cash,
                        tca.opportunity_cost_cash,
                        tca.explicit_fees_cash,
                    ],
                }],
            });
            tables.push(ReportTable {
                title: String::from("Perold 4-Part Implementation Shortfall"),
                headers: vec![String::from("Component"), String::from("Cost (Cash)")],
                rows: vec![
                    vec![
                        String::from("Delay Slippage"),
                        format!("{:+.2}", tca.delay_cost_cash),
                    ],
                    vec![
                        String::from("Execution / Market Impact"),
                        format!("{:+.2}", tca.execution_impact_cash),
                    ],
                    vec![
                        String::from("Unfilled Opportunity Cost"),
                        format!("{:+.2}", tca.opportunity_cost_cash),
                    ],
                    vec![
                        String::from("Explicit Fees / Rebates"),
                        format!("{:+.2}", tca.explicit_fees_cash),
                    ],
                    vec![
                        String::from("Total Implementation Shortfall"),
                        format!(
                            "{:+.2} ({:+.2} bps)",
                            tca.total_shortfall_cash, tca.total_shortfall_bps
                        ),
                    ],
                ],
            });
        }

        Report {
            title: self.title.clone(),
            kicker: String::from("STRATYX DESK BLOTTER"),
            meta: format!("Stratyx {}", env!("CARGO_PKG_VERSION")),
            kpis,
            charts,
            tables,
            ..Report::default()
        }
    }
}

pub(crate) fn escape_html(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Renders a deterministic 80-column plain-text trading desk blotter summary.
#[must_use]
pub fn render_blotter_text(summary: &TearsheetSummary) -> String {
    summary.to_report().to_text()
}

/// Renders a self-contained, zero-CDN HTML5 tearsheet with inline SVG charts.
#[must_use]
pub fn render_tearsheet_html(summary: &TearsheetSummary, theme: ReportTheme) -> String {
    summary.to_report().to_html_with_theme(theme)
}

#[cfg(test)]
mod tests {
    use stratyx_analytics::{ImplementationShortfallBreakdown, ImplementationShortfallInput};
    use stratyx_core::{Result, Side};

    use crate::{
        MAX_TEXT_WIDTH, ReportTheme, TearsheetSummary, render_blotter_text, render_tearsheet_html,
    };

    #[test]
    fn structured_report_respects_80_col_blotter_and_renders_svg_charts() -> Result<()> {
        let tca = ImplementationShortfallBreakdown::compute(&ImplementationShortfallInput {
            side: Side::Buy,
            target_qty: 1_000.0,
            executed_qty: 900.0,
            decision_price: 100.0,
            arrival_price: 100.10,
            avg_fill_price: 100.25,
            horizon_close_price: 100.50,
            explicit_fees_cash: 10.0,
        })?;
        let summary = TearsheetSummary {
            title: String::from("AS L3 Quoter <BTCUSDT>"),
            sharpe_ratio: 2.85,
            deflated_sharpe_prob: 0.982,
            max_drawdown_pct: 3.40,
            fill_count: 14_250,
            tca: Some(tca),
            risk_metrics: None,
            equity_curve: vec![100.0, 101.2, 100.9, 103.5],
        };
        let txt = render_blotter_text(&summary);
        assert!(txt.contains("STRATYX DESK BLOTTER"));
        assert!(
            txt.lines()
                .all(|line| line.chars().count() <= MAX_TEXT_WIDTH)
        );

        let html = render_tearsheet_html(&summary, ReportTheme::Auto);
        assert!(html.contains("&lt;BTCUSDT&gt;"));
        assert!(html.contains("lg-light"));
        assert!(html.contains("lg-dark"));
        assert!(html.contains("<svg"));
        assert!(html.contains("<rect"));
        Ok(())
    }
}
