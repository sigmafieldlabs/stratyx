//! Signature SigmaField `Report` engine (`P7`: `RP01`) producing deterministic 80-column plain-text
//! desk blotters (`Display` / `to_text`) and self-contained, zero-CDN, light/dark CSS-variable
//! HTML5 tearsheets with multi-section navigation, Option B (`"Stratyx X"`) inline brand marks,
//! automated strategy health badges, OKLab monthly return heatmaps, diverging weight strips, and
//! 10 pure-Rust inline SVG chart geometries.
//!
//! Pure Rust and `wasm32-unknown-unknown` compatible.

pub mod builders;
pub mod tearsheet;

pub use builders::{
    BacktestReportConfig, L3ReplayReportConfig, TournamentCandidateView, WalkForwardFoldView,
    build_backtest_tearsheet, build_l3_replay_tearsheet, build_tournament_tearsheet,
    build_walk_forward_tearsheet,
};
pub use tearsheet::{
    BadgeTone, ChartKind, ChartSeries, LOGO_DARK_SVG, LOGO_LIGHT_SVG, MAX_TEXT_WIDTH, Report,
    ReportBadge, ReportChart, ReportKpi, ReportSection, ReportTable, ReportTheme, SectionBlock,
    TearsheetSummary, render_blotter_text, render_tearsheet_html, sha256_short_digest,
};
