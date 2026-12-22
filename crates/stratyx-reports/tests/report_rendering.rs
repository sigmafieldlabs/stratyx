//! Focused 80-column desk blotter width, light/dark CSS-variable HTML5 tearsheet, Option B inline
//! SVG brand lockup, multi-section navigation, monthly return heatmap, weight strip, and 10 SVG
//! chart rendering tests for `stratyx-reports`.

use stratyx_analytics::{
    BacktestTearsheetInput, BacktestTearsheetStats, ImplementationShortfallBreakdown,
    ImplementationShortfallInput, L3FillRecord, L3TearsheetStats, PortfolioRiskMetrics,
};
use stratyx_core::{Result, Side, UnixNanos};
use stratyx_reports::{
    BacktestReportConfig, ChartKind, ChartSeries, L3ReplayReportConfig, MAX_TEXT_WIDTH, Report,
    ReportChart, ReportKpi, ReportTable, ReportTheme, TearsheetSummary, build_backtest_tearsheet,
    build_l3_replay_tearsheet, render_blotter_text, render_tearsheet_html,
};

#[test]
fn report_to_text_never_exceeds_80_columns_even_with_long_titles_and_cells() {
    let rep = Report {
        title: String::from(
            "An Extraordinarily Long Institutional Multi-Asset Strategy Tournament Report Title Exceeding Eighty Columns",
        ),
        kicker: String::from("STRATYX INSTITUTIONAL RISK & EXECUTION"),
        meta: String::from(
            "Universe: AAPL/MSFT/NVDA/SPY | Horizon: 252d | Cost: 4bps + SqrtImpact",
        ),
        kpis: vec![
            ReportKpi {
                label: String::from("Annualized Net Sharpe"),
                value: String::from("2.48"),
                subvalue: Some(String::from("PSR 99.1%")),
            },
            ReportKpi {
                label: String::from("99% Cornish-Fisher VaR"),
                value: String::from("1.82%"),
                subvalue: Some(String::from("CVaR 2.15%")),
            },
        ],
        charts: vec![ReportChart {
            title: String::from("Portfolio Equity Trajectory"),
            subtitle: String::from("USD Net of Impact"),
            x_labels: vec![String::from("T0"), String::from("T1"), String::from("T2")],
            kind: ChartKind::Line,
            series: vec![ChartSeries {
                name: String::from("Strategy"),
                values: vec![100.0, 104.5, 109.2],
            }],
        }],
        tables: vec![ReportTable {
            title: String::from("Attribution"),
            headers: vec![
                String::from("Component"),
                String::from("Description"),
                String::from("Contribution"),
            ],
            rows: vec![vec![
                String::from("Alpha"),
                String::from(
                    "Very long descriptive cell text that must wrap or truncate cleanly within 80 columns",
                ),
                String::from("+142.5 bps"),
            ]],
        }],
        ..Report::default()
    };
    for line in rep.to_text().lines() {
        assert!(
            line.chars().count() <= MAX_TEXT_WIDTH,
            "exceeded 80 cols ({}): {line}",
            line.chars().count()
        );
    }
}

#[test]
fn report_to_html_renders_self_contained_svg_for_line_bar_and_waterfall_charts() {
    let rep = Report {
        title: String::from("Multi-Chart Tearsheet"),
        kicker: String::from("STRATYX"),
        meta: String::from("v0.1.0"),
        kpis: vec![],
        charts: vec![
            ReportChart {
                title: String::from("Line Chart"),
                subtitle: String::new(),
                x_labels: vec![String::from("A"), String::from("B")],
                kind: ChartKind::Line,
                series: vec![ChartSeries {
                    name: String::from("S1"),
                    values: vec![1.0, 2.0],
                }],
            },
            ReportChart {
                title: String::from("Bar Chart"),
                subtitle: String::new(),
                x_labels: vec![String::from("V1"), String::from("V2")],
                kind: ChartKind::Bar,
                series: vec![ChartSeries {
                    name: String::from("Markout"),
                    values: vec![1.5, -0.8],
                }],
            },
            ReportChart {
                title: String::from("Perold Waterfall"),
                subtitle: String::new(),
                x_labels: vec![
                    String::from("Delay"),
                    String::from("Impact"),
                    String::from("Opp"),
                    String::from("Fees"),
                ],
                kind: ChartKind::Waterfall,
                series: vec![ChartSeries {
                    name: String::from("IS"),
                    values: vec![2.1, 4.3, 1.0, 0.5],
                }],
            },
        ],
        tables: vec![],
        ..Report::default()
    };
    let html = rep.to_html();
    assert!(html.contains("<!DOCTYPE html>"));
    assert!(html.contains("lg-light"));
    assert!(html.contains("lg-dark"));
    assert!(html.matches("<svg").count() >= 5);
    assert!(!html.contains("https://cdn"));
}

#[test]
fn report_escapes_html_special_characters_in_titles_and_table_cells() {
    let rep = Report {
        title: String::from("Alpha <script>alert(1)</script> & Co"),
        kicker: String::from("RISK & TCA"),
        meta: String::from("A < B > C"),
        kpis: vec![],
        charts: vec![],
        tables: vec![ReportTable {
            title: String::from("Table <1>"),
            headers: vec![String::from("Col&1")],
            rows: vec![vec![String::from("<img onerror=1>")]],
        }],
        ..Report::default()
    };
    let html = rep.to_html();
    assert!(!html.contains("<script>alert(1)</script>"));
    assert!(html.contains("&lt;script&gt;"));
}

#[test]
fn tearsheet_summary_renders_auto_light_dark_themes_tca_and_risk_metrics() -> Result<()> {
    let tca = ImplementationShortfallBreakdown::compute(&ImplementationShortfallInput {
        side: Side::Buy,
        target_qty: 1_000.0,
        executed_qty: 950.0,
        decision_price: 100.0,
        arrival_price: 100.05,
        avg_fill_price: 100.15,
        horizon_close_price: 100.30,
        explicit_fees_cash: 10.0,
    })?;
    let risk = PortfolioRiskMetrics::from_returns(
        &[0.01, -0.005, 0.012, 0.004, -0.015, 0.009, 0.011, -0.003],
        252.0,
        0.0,
    )?;
    let summary = TearsheetSummary {
        title: String::from("Institutional Desk Summary"),
        sharpe_ratio: 2.15,
        deflated_sharpe_prob: 0.94,
        max_drawdown_pct: 2.4,
        fill_count: 128,
        tca: Some(tca),
        equity_curve: vec![100.0, 101.0, 100.5, 101.7, 102.1, 100.6, 101.5, 102.6],
        risk_metrics: Some(risk),
    };

    let txt = render_blotter_text(&summary);
    for line in txt.lines() {
        assert!(line.chars().count() <= MAX_TEXT_WIDTH);
    }
    for theme in [ReportTheme::Auto, ReportTheme::Light, ReportTheme::Dark] {
        let html = render_tearsheet_html(&summary, theme);
        assert!(html.contains("<!DOCTYPE html>"));
        assert!(html.contains("Cornish-Fisher"));
        assert_every_table_matches_header_alignment(&html);
    }
    Ok(())
}

#[test]
fn flagship_backtest_and_l3_tearsheets_render_all_sections_within_80_cols() -> Result<()> {
    let n_periods = 320_usize;
    let symbols = vec![String::from("AAPL"), String::from("NVDA")];
    let base_ns = 1_672_704_000_000_000_000_u64;
    let day_ns = 86_400_000_000_000_u64;
    let ts: Vec<UnixNanos> = (0..=n_periods)
        .map(|t| UnixNanos(base_ns + (t as u64) * day_ns))
        .collect();

    let mut weights = Vec::with_capacity(n_periods * 2);
    let mut asset_rets = Vec::with_capacity(n_periods * 2);
    let mut gross_rets = Vec::with_capacity(n_periods);
    let mut net_rets = Vec::with_capacity(n_periods);
    let mut bench_rets = Vec::with_capacity(n_periods);
    for t in 0..n_periods {
        let tf = t as f64;
        let w0 = 0.55 * libm::sin(tf * 0.08);
        let w1 = 0.45 * libm::cos(tf * 0.06);
        let r0 = 0.0008 + 0.012 * libm::sin(tf * 0.25);
        let r1 = 0.0010 + 0.014 * libm::cos(tf * 0.21);
        weights.extend_from_slice(&[w0, w1]);
        asset_rets.extend_from_slice(&[r0, r1]);
        let gr = w0 * r0 + w1 * r1;
        gross_rets.push(gr);
        net_rets.push(gr - 0.0001);
        bench_rets.push(0.0005 + 0.009 * libm::sin(tf * 0.19));
    }

    let bt_stats = BacktestTearsheetStats::compute(&BacktestTearsheetInput {
        symbols: &symbols,
        close_timestamps: &ts,
        target_weights: &weights,
        asset_returns: &asset_rets,
        net_returns: &net_rets,
        gross_returns: &gross_rets,
        benchmark: Some(("SPY", &bench_rets)),
        initial_equity: 1_000_000.0,
        periods_per_year: 252.0,
        risk_free_per_period: 0.0,
        linear_cost_rate: 0.0003,
        sqrt_impact_y: 0.30,
        asset_volatilities: &[0.016, 0.022],
        asset_adv_notional: &[50_000_000.0, 50_000_000.0],
        carry_cost_per_period: &[0.00004, 0.00004],
    })?;

    let bt_rep = build_backtest_tearsheet(
        &BacktestReportConfig {
            strategy_name: "TSMOM + Carry",
            symbols: &symbols,
            target_weights: &weights,
            initial_equity: 1_000_000.0,
            periods_per_year: 252.0,
            linear_cost_bps: 3.0,
            sqrt_impact_y: 0.30,
            benchmark_name: Some("SPY"),
        },
        &bt_stats,
    );

    let bt_txt = bt_rep.to_text();
    assert!(bt_txt.contains("Monthly Net Returns Matrix"));
    assert!(bt_txt.lines().all(|l| l.chars().count() <= MAX_TEXT_WIDTH));

    let bt_html = bt_rep.to_html();
    assert!(bt_html.contains("<nav class=\"sx-nav\""));
    assert!(bt_html.contains("sx-heat"));
    assert!(bt_html.contains("SHA-256:"));
    assert!(bt_html.contains("Jensen&#39;s Alpha"));
    assert!(bt_html.contains("th.num,td.num{text-align:center}"));
    assert!(bt_html.contains(
        "<th class=\"num\">Strategy (Net)</th><th class=\"num\">Strategy (Gross)</th><th class=\"num\">SPY</th>"
    ));
    assert_every_table_matches_header_alignment(&bt_html);

    let l3_stats = L3TearsheetStats::compute(
        UnixNanos(0),
        UnixNanos(3_000_000),
        185.02,
        185.05,
        8,
        &[
            L3FillRecord {
                timestamp_ns: UnixNanos(1_000_000),
                client_order_id: 1,
                side: Side::Buy,
                is_maker: true,
                fill_price: 185.00,
                mid_at_fill: 185.02,
                mid_after_horizon: 185.04,
                qty_lots: 20,
                fee_cash: -0.55,
            },
            L3FillRecord {
                timestamp_ns: UnixNanos(2_000_000),
                client_order_id: 2,
                side: Side::Sell,
                is_maker: true,
                fill_price: 185.06,
                mid_at_fill: 185.04,
                mid_after_horizon: 185.03,
                qty_lots: 20,
                fee_cash: -0.55,
            },
        ],
    );
    let l3_rep = build_l3_replay_tearsheet(
        &L3ReplayReportConfig {
            symbol: "AAPL",
            strategy_name: "Avellaneda-Stoikov",
            events_processed: 400,
            orders_submitted: 8,
            fill_count: 2,
            maker_fill_ratio: 1.0,
            cancel_reject_races: 0,
            final_inventory_lots: 0,
            queue_model_label: "ExactL3Fifo",
            max_order_lots: 100,
            max_position_lots: 500,
            maker_bps: -1.5,
            taker_bps: 2.5,
            entry_latency_ns: 15_000,
            ack_latency_ns: 15_000,
            mid_price_series: &[185.02, 185.04, 185.05],
            inventory_series: &[0.0, 20.0, 0.0],
        },
        &l3_stats,
    );
    assert!(
        l3_rep
            .to_text()
            .lines()
            .all(|l| l.chars().count() <= MAX_TEXT_WIDTH)
    );
    let l3_html = l3_rep.to_html();
    assert!(l3_html.contains("Spread Capture Edge"));
    assert_every_table_matches_header_alignment(&l3_html);
    Ok(())
}

fn assert_every_table_matches_header_alignment(html: &str) {
    let mut rest = html;
    while let Some(t_start) = rest.find("<table") {
        let after_open = &rest[t_start..];
        let Some(tag_end) = after_open.find('>') else {
            break;
        };
        let table_tag = &after_open[..=tag_end];
        let Some(t_close) = after_open.find("</table>") else {
            break;
        };
        let table_inner = &after_open[tag_end + 1..t_close];
        rest = &after_open[t_close + "</table>".len()..];

        if table_tag.contains("sx-heat") {
            continue;
        }
        let Some(th_s) = table_inner.find("<thead><tr>") else {
            continue;
        };
        let Some(th_e) = table_inner.find("</tr></thead>") else {
            continue;
        };
        let thead_row = &table_inner[th_s + "<thead><tr>".len()..th_e];
        let mut header_is_num = Vec::new();
        let mut th_scan = thead_row;
        while let Some(p) = th_scan.find("<th") {
            let s = &th_scan[p..];
            let Some(ge) = s.find('>') else {
                break;
            };
            header_is_num.push(s[..ge].contains("class=\"num\""));
            let Some(ce) = s.find("</th>") else {
                break;
            };
            th_scan = &s[ce + 5..];
        }

        let Some(tb_s) = table_inner.find("<tbody>") else {
            continue;
        };
        let Some(tb_e) = table_inner.find("</tbody>") else {
            continue;
        };
        let mut tr_scan = &table_inner[tb_s + "<tbody>".len()..tb_e];
        while let Some(rp) = tr_scan.find("<tr") {
            let rs = &tr_scan[rp..];
            let Some(rge) = rs.find('>') else {
                break;
            };
            let tr_tag = &rs[..=rge];
            let Some(rce) = rs.find("</tr>") else {
                break;
            };
            let tr_body = &rs[rge + 1..rce];
            tr_scan = &rs[rce + 5..];
            if tr_tag.contains("sx-cat") || tr_tag.contains("sx-hfoot") {
                continue;
            }
            let mut row_is_num = Vec::new();
            let mut td_scan = tr_body;
            while let Some(dp) = td_scan.find("<td") {
                let ds = &td_scan[dp..];
                let Some(dge) = ds.find('>') else {
                    break;
                };
                row_is_num.push(ds[..dge].contains("class=\"num\""));
                let Some(dce) = ds.find("</td>") else {
                    break;
                };
                td_scan = &ds[dce + 5..];
            }
            assert_eq!(
                row_is_num, header_is_num,
                "table row cell classes did not match header alignment: {tr_body}"
            );
        }
    }
}
