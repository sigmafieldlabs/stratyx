//! High-craft institutional multi-section tearsheet constructors for quantitative multi-asset
//! backtests, closed-loop L3 microstructure replays, `DSR / CSCV-PBO` tournaments, and rolling
//! walk-forward out-of-sample validations.

use stratyx_analytics::{
    BacktestTearsheetStats, CscvPboResult, L3TearsheetStats, PerformanceColumnStats,
};

use crate::tearsheet::{
    BadgeTone, ChartKind, ChartSeries, Report, ReportBadge, ReportChart, ReportKpi, ReportSection,
    ReportTable, SectionBlock, sha256_short_digest,
};

/// Metadata & configuration describing a single-strategy quantitative backtest tearsheet.
#[derive(Debug, Clone)]
pub struct BacktestReportConfig<'a> {
    /// Strategy display title.
    pub strategy_name: &'a str,
    /// Ordered tradable universe symbols.
    pub symbols: &'a [String],
    /// Row-major `n_periods × n_assets` target weights (for the `Asset × Time` weight strip).
    pub target_weights: &'a [f64],
    /// Initial capital in quote currency.
    pub initial_equity: f64,
    /// Annualization frequency (`252.0` daily, `365.0` crypto).
    pub periods_per_year: f64,
    /// Proportional half-spread + fee assumption in basis points (`e.g. 3.0`).
    pub linear_cost_bps: f64,
    /// Non-linear square-root market-impact $Y$ coefficient.
    pub sqrt_impact_y: f64,
    /// Optional benchmark label (`"SPY"`, `"1/N Universe B&H"`, etc.).
    pub benchmark_name: Option<&'a str>,
}

/// Constructs the 6-section Stratyx Quantitative Strategy Backtest Tearsheet.
#[must_use]
pub fn build_backtest_tearsheet(
    cfg: &BacktestReportConfig<'_>,
    st: &BacktestTearsheetStats,
) -> Report {
    let n_periods = st.period_labels.len();
    let n_assets = cfg.symbols.len();
    let start_lbl = st.equity_labels.first().map_or("Start", String::as_str);
    let end_lbl = st.equity_labels.last().map_or("End", String::as_str);
    let freq_word = if (cfg.periods_per_year - 252.0).abs() < 5.0 {
        "Daily (252/yr)"
    } else if (cfg.periods_per_year - 365.0).abs() < 5.0 {
        "Crypto Daily (365/yr)"
    } else if cfg.periods_per_year > 1_000.0 {
        "Intraday"
    } else {
        "Periodic"
    };

    let bench_meta = cfg
        .benchmark_name
        .map_or_else(String::new, |b| format!(" | Benchmark {b}"));
    let meta = format!(
        "{start_lbl} to {end_lbl} ({n_periods} bars) | {n_assets} Assets · {freq_word} | Cost {:.1} bps + Sqrt(Y={:.2}){bench_meta}",
        cfg.linear_cost_bps, cfg.sqrt_impact_y
    );

    let psr_pct = st.net_stats.probabilistic_sharpe_ratio * 100.0;
    let max_dd = st.net_stats.max_drawdown_pct;
    let ret_pct = st.friction.friction_retention_pct;
    let cf_var = st.net_stats.cornish_fisher_var_99_pct;
    let cap_m = st.friction.estimated_capacity_usd / 1_000_000.0;

    let badges = vec![
        ReportBadge {
            label: String::from("PSR Significance"),
            value: format!("{psr_pct:.1}%"),
            tone: if psr_pct >= 95.0 {
                BadgeTone::Pass
            } else if psr_pct >= 80.0 {
                BadgeTone::Warn
            } else {
                BadgeTone::Alert
            },
        },
        ReportBadge {
            label: String::from("Smart Sharpe"),
            value: format!("{:.2}", st.net_stats.smart_sharpe_ratio),
            tone: if st.net_stats.smart_sharpe_ratio >= 1.0 {
                BadgeTone::Pass
            } else if st.net_stats.smart_sharpe_ratio >= 0.4 {
                BadgeTone::Warn
            } else {
                BadgeTone::Alert
            },
        },
        ReportBadge {
            label: String::from("Max Drawdown"),
            value: format!("−{max_dd:.2}%"),
            tone: if max_dd <= 15.0 {
                BadgeTone::Pass
            } else if max_dd <= 25.0 {
                BadgeTone::Warn
            } else {
                BadgeTone::Alert
            },
        },
        ReportBadge {
            label: String::from("Alpha Retained Net"),
            value: format!("{ret_pct:.0}%"),
            tone: if ret_pct >= 70.0 {
                BadgeTone::Pass
            } else if ret_pct >= 45.0 {
                BadgeTone::Warn
            } else {
                BadgeTone::Alert
            },
        },
        ReportBadge {
            label: String::from("99% CF-VaR"),
            value: format!("{cf_var:.2}%"),
            tone: if cf_var <= 3.0 {
                BadgeTone::Pass
            } else if cf_var <= 5.0 {
                BadgeTone::Warn
            } else {
                BadgeTone::Alert
            },
        },
        ReportBadge {
            label: String::from("Sqrt Capacity"),
            value: format!("${cap_m:.1}M"),
            tone: BadgeTone::Info,
        },
    ];

    let final_eq = st
        .net_equity_curve
        .last()
        .copied()
        .unwrap_or(cfg.initial_equity);
    let total_cost = st.friction.linear_spread_fee_cash
        + st.friction.sqrt_impact_cash
        + st.friction.borrow_carry_cash;

    let fifth_kpi = if let Some(rel) = &st.relative_stats {
        ReportKpi {
            label: format!("Info Ratio vs {}", rel.benchmark_name),
            value: format!("{:+.2}", rel.information_ratio),
            subvalue: Some(format!(
                "α {:+.2}% · β {:.2}",
                rel.alpha_annualized * 100.0,
                rel.beta
            )),
        }
    } else {
        ReportKpi {
            label: String::from("Profit Factor & Win %"),
            value: format!("{:.2}x", st.net_stats.profit_factor),
            subvalue: Some(format!(
                "Win {:.1}% · ½-Kelly {:.2}x",
                st.net_stats.win_rate * 100.0,
                st.net_stats.half_kelly_fraction
            )),
        }
    };

    let kpis = vec![
        ReportKpi {
            label: String::from("CAGR (Net)"),
            value: format!("{:+.2}%", st.net_stats.cagr * 100.0),
            subvalue: Some(format!(
                "Total {:+.1}% ({})",
                st.net_stats.cumulative_return * 100.0,
                fmt_money_compact(final_eq)
            )),
        },
        ReportKpi {
            label: String::from("Annualized Sharpe"),
            value: format!("{:.2}", st.net_stats.sharpe_ratio),
            subvalue: Some(format!(
                "Smart {:.2} · PSR {psr_pct:.1}%",
                st.net_stats.smart_sharpe_ratio
            )),
        },
        ReportKpi {
            label: String::from("Sortino / Calmar"),
            value: format!(
                "{:.2} / {:.2}",
                st.net_stats.sortino_ratio, st.net_stats.calmar_ratio
            ),
            subvalue: Some(format!(
                "Omega {:.2} · UPI {:.2}",
                st.net_stats.omega_ratio, st.net_stats.ulcer_performance_index
            )),
        },
        ReportKpi {
            label: String::from("Max Drawdown"),
            value: format!("−{max_dd:.2}%"),
            subvalue: Some(format!(
                "Ulcer {:.2}% · CDaR95 {:.2}%",
                st.net_stats.ulcer_index_pct, st.net_stats.cdar_95_pct
            )),
        },
        fifth_kpi,
        ReportKpi {
            label: String::from("Friction & Capacity"),
            value: fmt_money_compact(total_cost),
            subvalue: Some(format!(
                "{:.0} bps/yr · Cap ${cap_m:.1}M",
                st.friction.annualized_cost_drag_bps
            )),
        },
    ];

    // ── Section 1: Comprehensive 3-Column (or 2-Column) Statistics Scorecard ──
    let scorecard_table = build_scorecard_table(st);

    // ── Section 2: Cumulative Growth & Gross-to-Net Friction Survival ──
    let mut growth_series = vec![
        ChartSeries {
            name: format!("{} (Net)", cfg.strategy_name),
            values: st.net_equity_curve.clone(),
        },
        ChartSeries {
            name: format!("{} (Gross)", cfg.strategy_name),
            values: st.gross_equity_curve.clone(),
        },
    ];
    if let (Some(bm_name), Some(bm_eq)) = (cfg.benchmark_name, &st.benchmark_equity_curve) {
        growth_series.push(ChartSeries {
            name: format!("{bm_name} Benchmark"),
            values: bm_eq.clone(),
        });
    }

    let linear_growth_chart = ReportChart {
        title: String::from("Cumulative Portfolio Growth ($)"),
        subtitle: format!(
            "Compounded growth of {} comparing Net-of-Friction, Gross Alpha, and Benchmark",
            fmt_money_compact(cfg.initial_equity)
        ),
        x_labels: st.equity_labels.clone(),
        kind: ChartKind::Line,
        series: growth_series.clone(),
    };
    let log_growth_chart = ReportChart {
        title: String::from("Log-Scale Cumulative Growth ($)"),
        subtitle: String::from(
            "Logarithmic scale where equal vertical moves represent equal % gains",
        ),
        x_labels: st.equity_labels.clone(),
        kind: ChartKind::LogGrowth,
        series: growth_series,
    };
    let friction_bridge_chart = ReportChart {
        title: String::from("Gross-to-Net Alpha Friction Bridge ($)"),
        subtitle: String::from(
            "Decomposition of gross profit across spread/fees, sqrt impact, and carry",
        ),
        x_labels: vec![
            String::from("Gross Alpha"),
            String::from("Spread/Fees"),
            String::from("Sqrt Impact"),
            String::from("Borrow/Carry"),
            String::from("Net PnL"),
        ],
        kind: ChartKind::PnlBridge,
        series: vec![ChartSeries {
            name: String::from("PnL Bridge"),
            values: vec![
                st.friction.gross_pnl_cash,
                -st.friction.linear_spread_fee_cash,
                -st.friction.sqrt_impact_cash,
                -st.friction.borrow_carry_cash,
            ],
        }],
    };

    // ── Section 3: Drawdowns & Top-5 Worst Drawdown Episodes ──
    let mut dd_series = vec![ChartSeries {
        name: format!("{} Drawdown", cfg.strategy_name),
        values: st.net_drawdown_pct.clone(),
    }];
    if let (Some(bm_name), Some(bm_dd)) = (cfg.benchmark_name, &st.benchmark_drawdown_pct) {
        dd_series.push(ChartSeries {
            name: format!("{bm_name} Benchmark"),
            values: bm_dd.clone(),
        });
    }
    let dd_chart = ReportChart {
        title: String::from("Underwater Drawdown Excursion (%)"),
        subtitle: String::from("Percentage decline below running high-water mark (0% = at peak)"),
        x_labels: st.equity_labels.clone(),
        kind: ChartKind::Drawdown,
        series: dd_series,
    };

    let dd_rows: Vec<Vec<String>> = if st.top_drawdowns.is_empty() {
        vec![vec![
            String::from("1"),
            start_lbl.to_owned(),
            end_lbl.to_owned(),
            String::from("—"),
            String::from("0.00%"),
            String::from("0"),
            String::from("0"),
            String::from("0"),
        ]]
    } else {
        st.top_drawdowns
            .iter()
            .map(|ep| {
                vec![
                    format!("#{}", ep.rank),
                    ep.peak_label.clone(),
                    ep.valley_label.clone(),
                    ep.recovery_label.clone(),
                    format!("−{:.2}%", ep.depth_pct),
                    format!("{} bars", ep.decline_periods),
                    ep.recovery_periods
                        .map_or_else(|| String::from("Ongoing"), |r| format!("{r} bars")),
                    format!("{} bars", ep.total_periods),
                ]
            })
            .collect()
    };
    let dd_table = ReportTable {
        title: String::from("Top-5 Worst Underwater Drawdown Episodes"),
        headers: vec![
            String::from("Rank"),
            String::from("Peak"),
            String::from("Valley"),
            String::from("Recovery"),
            String::from("Depth"),
            String::from("Decline"),
            String::from("Recovery Span"),
            String::from("Total Span"),
        ],
        rows: dd_rows,
    };

    // ── Section 4: Rolling Regime Stability ──
    let mut roll_sr_series = vec![ChartSeries {
        name: format!("{} Rolling SR", cfg.strategy_name),
        values: st.rolling_sharpe.clone(),
    }];
    if let (Some(bm_name), Some(bm_sr)) = (cfg.benchmark_name, &st.rolling_benchmark_sharpe) {
        roll_sr_series.push(ChartSeries {
            name: format!("{bm_name} Benchmark"),
            values: bm_sr.clone(),
        });
    }
    roll_sr_series.push(ChartSeries {
        name: String::from("__REF__:SR = 0"),
        values: vec![0.0],
    });
    roll_sr_series.push(ChartSeries {
        name: String::from("__REF__:SR = 1.0"),
        values: vec![1.0],
    });

    let roll_sr_chart = ReportChart {
        title: format!("Rolling {}-Bar Annualized Sharpe Ratio", st.rolling_window),
        subtitle: String::from("Time-varying risk-adjusted consistency across market regimes"),
        x_labels: st.rolling_labels.clone(),
        kind: ChartKind::Line,
        series: roll_sr_series,
    };

    let mut roll_vol_series = vec![ChartSeries {
        name: format!("{} Volatility", cfg.strategy_name),
        values: st.rolling_volatility_pct.clone(),
    }];
    if let (Some(bm_name), Some(bm_vol)) =
        (cfg.benchmark_name, &st.rolling_benchmark_volatility_pct)
    {
        roll_vol_series.push(ChartSeries {
            name: format!("{bm_name} Benchmark"),
            values: bm_vol.clone(),
        });
    }
    let roll_vol_chart = ReportChart {
        title: format!(
            "Rolling {}-Bar Annualized Volatility (%)",
            st.rolling_window
        ),
        subtitle: String::from("Realized portfolio risk dispersion vs. benchmark"),
        x_labels: st.rolling_labels.clone(),
        kind: ChartKind::Line,
        series: roll_vol_series,
    };

    let mut rolling_blocks = vec![SectionBlock::ChartPair(Box::new((
        roll_sr_chart,
        roll_vol_chart,
    )))];
    if let (Some(bm_name), Some(rbeta)) = (cfg.benchmark_name, &st.rolling_beta)
        && !rbeta.is_empty()
    {
        rolling_blocks.push(SectionBlock::Chart(ReportChart {
            title: format!("Rolling {}-Bar Market Beta to {bm_name}", st.rolling_window),
            subtitle: String::from(
                "Dynamic directional sensitivity to benchmark (β = 0 indicates market neutrality)",
            ),
            x_labels: st.rolling_labels.clone(),
            kind: ChartKind::Line,
            series: vec![
                ChartSeries {
                    name: format!("Rolling β ({bm_name})"),
                    values: rbeta.clone(),
                },
                ChartSeries {
                    name: String::from("__REF__:β = 0"),
                    values: vec![0.0],
                },
                ChartSeries {
                    name: String::from("__REF__:β = 1.0"),
                    values: vec![1.0],
                },
            ],
        }));
    }

    // ── Section 5: Calendar Seasonality & Return Distribution ──
    let hist_chart = ReportChart {
        title: String::from("Period Return Distribution & Fat-Tail VaR"),
        subtitle: String::from(
            "Empirical frequency vs. Normal bell curve with 95% VaR, 99% CVaR & 99% CF-VaR",
        ),
        x_labels: st
            .distribution
            .bin_centers_pct
            .iter()
            .map(|c| format!("{c:+.2}%"))
            .collect(),
        kind: ChartKind::Histogram,
        series: vec![
            ChartSeries {
                name: String::from("Empirical"),
                values: st.distribution.empirical_counts.clone(),
            },
            ChartSeries {
                name: String::from("Normal Fit"),
                values: st.distribution.normal_fit_counts.clone(),
            },
            ChartSeries {
                name: format!(
                    "95% VaR ({:.2}%)|99% CVaR ({:.2}%)|99% CF-VaR ({:.2}%)",
                    st.distribution.var_95_line_pct,
                    st.distribution.cvar_99_line_pct,
                    st.distribution.cf_var_99_line_pct
                ),
                values: vec![
                    st.distribution.var_95_line_pct,
                    st.distribution.cvar_99_line_pct,
                    st.distribution.cf_var_99_line_pct,
                ],
            },
        ],
    };

    let mut seasonality_blocks = Vec::new();
    if !st.monthly_returns.is_empty() {
        seasonality_blocks.push(SectionBlock::MonthlyHeatmap {
            title: String::from("Monthly Net Returns Matrix (%)"),
            subtitle: String::from(
                "Compounded monthly returns (Jan–Dec), full-year YTD, and historical monthly win rate",
            ),
            rows: st.monthly_returns.clone(),
            win_rates_pct: st.monthly_win_rates_pct,
        });

        let mut yr_series = vec![
            ChartSeries {
                name: String::from("Strategy (Net)"),
                values: st.yearly_returns.iter().map(|y| y.net_pct).collect(),
            },
            ChartSeries {
                name: String::from("Strategy (Gross)"),
                values: st.yearly_returns.iter().map(|y| y.gross_pct).collect(),
            },
        ];
        if let Some(bm_name) = cfg.benchmark_name {
            yr_series.push(ChartSeries {
                name: format!("{bm_name} Benchmark"),
                values: st
                    .yearly_returns
                    .iter()
                    .map(|y| y.benchmark_pct.unwrap_or(0.0))
                    .collect(),
            });
        }
        let yearly_chart = ReportChart {
            title: String::from("Calendar-Year Compounded Returns (%)"),
            subtitle: String::from("Annual net vs. gross performance and benchmark comparison"),
            x_labels: st
                .yearly_returns
                .iter()
                .map(|y| y.year.to_string())
                .collect(),
            kind: ChartKind::Bar,
            series: yr_series,
        };
        seasonality_blocks.push(SectionBlock::ChartPair(Box::new((
            yearly_chart,
            hist_chart,
        ))));
    } else {
        seasonality_blocks.push(SectionBlock::Chart(hist_chart));
    }

    // ── Section 6: Portfolio Exposure, Weight Strip, Asset Attribution & Provenance ──
    let exposure_chart = ReportChart {
        title: String::from("Signed Long / Short Exposure & Gross Leverage (%)"),
        subtitle: String::from(
            "Long (+), Short (−), signed Net Exposure, and Gross Leverage envelope",
        ),
        x_labels: st.period_labels.clone(),
        kind: ChartKind::ExposureArea,
        series: vec![
            ChartSeries {
                name: String::from("Long Exposure"),
                values: st
                    .friction
                    .long_exposure_series
                    .iter()
                    .map(|v| v * 100.0)
                    .collect(),
            },
            ChartSeries {
                name: String::from("Short Exposure"),
                values: st
                    .friction
                    .short_exposure_series
                    .iter()
                    .map(|v| v * 100.0)
                    .collect(),
            },
            ChartSeries {
                name: String::from("Net Exposure"),
                values: st
                    .friction
                    .net_exposure_series
                    .iter()
                    .map(|v| v * 100.0)
                    .collect(),
            },
            ChartSeries {
                name: String::from("Gross Leverage"),
                values: st
                    .friction
                    .gross_leverage_series
                    .iter()
                    .map(|v| v * 100.0)
                    .collect(),
            },
        ],
    };

    let tornado_chart = ReportChart {
        title: String::from("Per-Asset Net PnL Contribution ($)"),
        subtitle: String::from(
            "Realized dollar profit net of proportional fees, sqrt impact, and carry",
        ),
        x_labels: st
            .asset_attribution
            .iter()
            .map(|a| a.symbol.clone())
            .collect(),
        kind: ChartKind::HorizontalBar,
        series: vec![ChartSeries {
            name: String::from("Net PnL ($)"),
            values: st
                .asset_attribution
                .iter()
                .map(|a| a.net_pnl_cash)
                .collect(),
        }],
    };

    let attr_table = ReportTable {
        title: String::from("Per-Asset Performance, Turnover & Friction Attribution"),
        headers: vec![
            String::from("Asset"),
            String::from("Mean Wt"),
            String::from("Gross Wt"),
            String::from("Long %"),
            String::from("Ann. Turn"),
            String::from("Gross PnL"),
            String::from("Friction"),
            String::from("Net PnL"),
            String::from("Hit Rate"),
        ],
        rows: st
            .asset_attribution
            .iter()
            .map(|a| {
                vec![
                    a.symbol.clone(),
                    format!("{:+.1}%", a.mean_weight_pct),
                    format!("{:.1}%", a.mean_abs_weight_pct),
                    format!("{:.0}%", a.long_share_pct),
                    format!("{:.1}x", a.annualized_turnover),
                    fmt_signed_money(a.gross_pnl_cash),
                    fmt_money_compact(a.cost_drag_cash),
                    fmt_signed_money(a.net_pnl_cash),
                    format!("{:.1}%", a.hit_rate_pct),
                ]
            })
            .collect(),
    };

    let digest_input = format!(
        "bt:{}:{}:{}:{:.2}:{:.2}:{:.4}:{:.4}:{:.6}",
        cfg.strategy_name,
        cfg.symbols.join(","),
        n_periods,
        cfg.initial_equity,
        cfg.periods_per_year,
        cfg.linear_cost_bps,
        cfg.sqrt_impact_y,
        st.net_stats.cumulative_return
    );
    let digest = sha256_short_digest(&digest_input);

    let methodology_bullets = vec![
        format!(
            "Execution & Friction Model: Linear spread/commission {:.1} bps one-way plus non-linear square-root market impact ΔP/P = {:.2}·σ·√(Q/ADV) and continuous short-borrow/funding carry.",
            cfg.linear_cost_bps, cfg.sqrt_impact_y
        ),
        format!(
            "Statistical Rigor: Smart Sharpe/Sortino apply Lo (2002) lag-1 autocorrelation penalties (ρ₁ = {:+.3}); Probabilistic Sharpe Ratio (PSR) adjusts estimator variance for empirical skewness ({:+.2}) and excess kurtosis ({:+.2}).",
            st.net_stats.autocorr_lag1, st.net_stats.skewness, st.net_stats.excess_kurtosis
        ),
        String::from(
            "Zero Look-Ahead Guarantee: Target weights w_t decided at bar close t earn period returns r_{t+1} over (t, t+1]; Point-in-Time fundamentals enforce known_at_ns <= close_ns(t).",
        ),
    ];

    let sections = vec![
        ReportSection {
            id: String::from("summary"),
            nav_label: String::from("Summary"),
            title: String::from("Executive Performance & Risk Scorecard"),
            subtitle: String::from(
                "Full institutional return, risk-adjusted, tail-loss, benchmark-relative, and friction metrics",
            ),
            blocks: vec![SectionBlock::Table(scorecard_table)],
        },
        ReportSection {
            id: String::from("growth"),
            nav_label: String::from("Growth & Friction"),
            title: String::from("Cumulative Growth & Friction Survival"),
            subtitle: String::from(
                "Compounded capital trajectory (linear and log scale) and 4-part Gross-to-Net cost attribution",
            ),
            blocks: vec![
                SectionBlock::Chart(linear_growth_chart),
                SectionBlock::ChartPair(Box::new((log_growth_chart, friction_bridge_chart))),
            ],
        },
        ReportSection {
            id: String::from("drawdowns"),
            nav_label: String::from("Drawdowns & Tail"),
            title: String::from("Underwater Drawdowns & Worst Episodes"),
            subtitle: String::from(
                "Peak-to-valley capital excursions, recovery durations, and benchmark drawdown comparison",
            ),
            blocks: vec![SectionBlock::Chart(dd_chart), SectionBlock::Table(dd_table)],
        },
        ReportSection {
            id: String::from("rolling"),
            nav_label: String::from("Rolling Stability"),
            title: String::from("Rolling Regime & Parameter Stability"),
            subtitle: format!(
                "Trailing {}-bar Sharpe, annualized volatility, and benchmark beta drift",
                st.rolling_window
            ),
            blocks: rolling_blocks,
        },
        ReportSection {
            id: String::from("seasonality"),
            nav_label: String::from("Seasonality & Tail"),
            title: String::from("Calendar Seasonality & Return Distribution"),
            subtitle: String::from(
                "Monthly seasonality matrix, calendar-year returns, and empirical vs. Gaussian tail distribution",
            ),
            blocks: seasonality_blocks,
        },
        ReportSection {
            id: String::from("attribution"),
            nav_label: String::from("Exposure & Assets"),
            title: String::from("Portfolio Exposure, Dynamic Weights & Asset Attribution"),
            subtitle: String::from(
                "Signed long/short leverage, constituent weight history, per-asset net PnL, and SHA-256 provenance",
            ),
            blocks: vec![
                SectionBlock::ChartPair(Box::new((exposure_chart, tornado_chart))),
                SectionBlock::WeightStrip {
                    title: String::from("Dynamic Constituent Weight Strip (Asset × Time)"),
                    subtitle: String::from(
                        "Diverging color intensity of signed target weights across rebalancing horizon",
                    ),
                    symbols: cfg.symbols.to_vec(),
                    x_labels: st.period_labels.clone(),
                    weights: cfg.target_weights.to_vec(),
                    n_periods,
                },
                SectionBlock::Table(attr_table),
                SectionBlock::Methodology {
                    title: String::from("Simulation Methodology & Reproducibility Provenance"),
                    bullets: methodology_bullets,
                    digest_hex: digest.clone(),
                },
            ],
        },
    ];

    Report {
        title: format!("{} — Quantitative Backtest Tearsheet", cfg.strategy_name),
        kicker: String::from("STRATYX QUANTITATIVE STRATEGY BACKTEST"),
        meta,
        kpis,
        charts: Vec::new(),
        tables: Vec::new(),
        badges,
        sections,
        provenance: Some(format!("SHA-256:{digest}")),
    }
}

fn build_scorecard_table(st: &BacktestTearsheetStats) -> ReportTable {
    let has_bm = st.benchmark_stats.is_some();
    let mut headers = vec![
        String::from("Metric"),
        String::from("Strategy (Net)"),
        String::from("Strategy (Gross)"),
    ];
    if let Some(bm) = &st.benchmark_stats {
        headers.push(bm.label.clone());
    }

    let push_col =
        |rows: &mut Vec<Vec<String>>, name: &str, f: fn(&PerformanceColumnStats) -> String| {
            let mut r = vec![name.to_owned(), f(&st.net_stats), f(&st.gross_stats)];
            if let Some(bm) = &st.benchmark_stats {
                r.push(f(bm));
            }
            rows.push(r);
        };
    let push_single =
        |rows: &mut Vec<Vec<String>>, name: &str, net_v: String, gross_v: String, bm_v: &str| {
            let mut r = vec![name.to_owned(), net_v, gross_v];
            if has_bm {
                r.push(bm_v.to_owned());
            }
            rows.push(r);
        };

    let mut rows: Vec<Vec<String>> = Vec::with_capacity(48);
    rows.push(vec![String::from("__SECTION__:Returns & Compounding")]);
    push_col(&mut rows, "Cumulative Return", |c| {
        format!("{:+.2}%", c.cumulative_return * 100.0)
    });
    push_col(&mut rows, "CAGR (Geometric Annual)", |c| {
        format!("{:+.2}%", c.cagr * 100.0)
    });
    push_col(&mut rows, "Annualized Arithmetic Return", |c| {
        format!("{:+.2}%", c.annualized_arithmetic_return * 100.0)
    });
    push_col(&mut rows, "Mean Period Return", |c| {
        format!("{:+.3}%", c.mean_period_return * 100.0)
    });
    push_col(&mut rows, "Best / Worst Period", |c| {
        format!(
            "{:+.2}% / {:+.2}%",
            c.best_period_return * 100.0,
            c.worst_period_return * 100.0
        )
    });
    if st.net_stats.best_month_return.is_some() {
        push_col(&mut rows, "Best / Worst Month", |c| {
            match (c.best_month_return, c.worst_month_return) {
                (Some(b), Some(w)) => format!("{:+.2}% / {:+.2}%", b * 100.0, w * 100.0),
                _ => String::from("—"),
            }
        });
        push_col(&mut rows, "Best / Worst Calendar Year", |c| {
            match (c.best_year_return, c.worst_year_return) {
                (Some(b), Some(w)) => format!("{:+.2}% / {:+.2}%", b * 100.0, w * 100.0),
                _ => String::from("—"),
            }
        });
        push_col(&mut rows, "Positive Months (%)", |c| {
            c.positive_months_pct
                .map_or_else(|| String::from("—"), |p| format!("{p:.1}%"))
        });
    }
    push_col(&mut rows, "Positive Periods / Win Rate", |c| {
        format!("{:.1}%", c.win_rate * 100.0)
    });
    push_col(&mut rows, "Time in Market", |c| {
        format!("{:.1}%", c.time_in_market_pct)
    });

    rows.push(vec![String::from("__SECTION__:Risk-Adjusted Ratios")]);
    push_col(&mut rows, "Sharpe Ratio", |c| {
        format!("{:.2}", c.sharpe_ratio)
    });
    push_col(&mut rows, "Smart Sharpe (AR1-Penalized)", |c| {
        format!("{:.2}", c.smart_sharpe_ratio)
    });
    push_col(&mut rows, "Probabilistic Sharpe (PSR > 0)", |c| {
        format!("{:.1}%", c.probabilistic_sharpe_ratio * 100.0)
    });
    push_col(&mut rows, "Sortino Ratio", |c| {
        format!("{:.2}", c.sortino_ratio)
    });
    push_col(&mut rows, "Smart Sortino (AR1-Penalized)", |c| {
        format!("{:.2}", c.smart_sortino_ratio)
    });
    push_col(&mut rows, "Calmar Ratio", |c| {
        format!("{:.2}", c.calmar_ratio)
    });
    push_col(&mut rows, "Omega Ratio", |c| {
        format!("{:.2}", c.omega_ratio)
    });
    push_col(&mut rows, "Gain-to-Pain Ratio", |c| {
        format!("{:.2}", c.gain_to_pain_ratio)
    });
    push_col(&mut rows, "Common Sense Ratio", |c| {
        format!("{:.2}", c.common_sense_ratio)
    });
    push_col(&mut rows, "Ulcer Performance Index (UPI)", |c| {
        format!("{:.2}", c.ulcer_performance_index)
    });
    push_col(&mut rows, "KeyQuant Serenity Index", |c| {
        format!("{:.2}", c.serenity_index)
    });

    rows.push(vec![String::from(
        "__SECTION__:Volatility, Drawdowns & Tail Risk",
    )]);
    push_col(&mut rows, "Annualized Volatility", |c| {
        format!("{:.2}%", c.annualized_volatility * 100.0)
    });
    push_col(&mut rows, "Downside Semi-Deviation", |c| {
        format!("{:.2}%", c.downside_deviation * 100.0)
    });
    push_col(&mut rows, "Max Drawdown", |c| {
        format!("−{:.2}%", c.max_drawdown_pct)
    });
    push_col(&mut rows, "Average Underwater Drawdown", |c| {
        format!("−{:.2}%", c.avg_drawdown_pct)
    });
    push_col(&mut rows, "Max Drawdown Duration", |c| {
        format!("{} bars", c.max_drawdown_duration_periods)
    });
    push_col(&mut rows, "Martin Ulcer Index", |c| {
        format!("{:.2}%", c.ulcer_index_pct)
    });
    push_col(&mut rows, "95% Conditional Drawdown (CDaR)", |c| {
        format!("−{:.2}%", c.cdar_95_pct)
    });
    push_col(&mut rows, "Skewness / Excess Kurtosis", |c| {
        format!("{:+.2} / {:+.2}", c.skewness, c.excess_kurtosis)
    });
    push_col(&mut rows, "Lag-1 Return Autocorrelation", |c| {
        format!("{:+.3}", c.autocorr_lag1)
    });
    push_col(&mut rows, "95% Historical VaR / CVaR", |c| {
        format!("{:.2}% / {:.2}%", c.var_95_pct, c.cvar_95_pct)
    });
    push_col(&mut rows, "99% Historical VaR / CVaR", |c| {
        format!("{:.2}% / {:.2}%", c.var_99_pct, c.cvar_99_pct)
    });
    push_col(&mut rows, "99% Cornish-Fisher Fat-Tail VaR", |c| {
        format!("{:.2}%", c.cornish_fisher_var_99_pct)
    });

    if let Some(rel) = &st.relative_stats {
        rows.push(vec![format!(
            "__SECTION__:Benchmark-Relative Attribution (vs {})",
            rel.benchmark_name
        )]);
        push_single(
            &mut rows,
            "Jensen's Alpha (Annualized)",
            format!("{:+.2}%", rel.alpha_annualized * 100.0),
            String::from("—"),
            "0.00%",
        );
        push_single(
            &mut rows,
            "Market Beta (Full Sample)",
            format!("{:.2}", rel.beta),
            String::from("—"),
            "1.00",
        );
        push_single(
            &mut rows,
            "Upside / Downside Beta",
            format!("{:.2} / {:.2}", rel.upside_beta, rel.downside_beta),
            String::from("—"),
            "1.00 / 1.00",
        );
        push_single(
            &mut rows,
            "Upside / Downside Capture",
            format!(
                "{:.1}% / {:.1}%",
                rel.upside_capture_pct, rel.downside_capture_pct
            ),
            String::from("—"),
            "100.0% / 100.0%",
        );
        push_single(
            &mut rows,
            "Correlation / R²",
            format!("{:+.2} / {:.2}", rel.correlation, rel.r_squared),
            String::from("—"),
            "+1.00 / 1.00",
        );
        push_single(
            &mut rows,
            "Active CAGR / Tracking Error",
            format!(
                "{:+.2}% / {:.2}%",
                rel.active_return_annualized * 100.0,
                rel.tracking_error_annualized * 100.0
            ),
            String::from("—"),
            "0.00% / 0.00%",
        );
        push_single(
            &mut rows,
            "Information Ratio",
            format!("{:+.2}", rel.information_ratio),
            String::from("—"),
            "0.00",
        );
    }

    rows.push(vec![String::from(
        "__SECTION__:Trading, Friction & Capital Sizing",
    )]);
    push_col(&mut rows, "Profit Factor / Payoff Ratio", |c| {
        format!("{:.2}x / {:.2}x", c.profit_factor, c.payoff_ratio)
    });
    push_col(&mut rows, "CPC Index / Tail Ratio", |c| {
        format!("{:.2} / {:.2}", c.cpc_index, c.tail_ratio)
    });
    push_col(&mut rows, "Max Consecutive Wins / Losses", |c| {
        format!("{} / {}", c.max_consecutive_wins, c.max_consecutive_losses)
    });
    push_col(&mut rows, "Full Kelly / Half-Kelly Leverage", |c| {
        format!("{:.2}x / {:.2}x", c.kelly_fraction, c.half_kelly_fraction)
    });
    push_single(
        &mut rows,
        "Mean / Max Gross Leverage",
        format!(
            "{:.2}x / {:.2}x",
            st.friction.mean_gross_leverage, st.friction.max_gross_leverage
        ),
        format!(
            "{:.2}x / {:.2}x",
            st.friction.mean_gross_leverage, st.friction.max_gross_leverage
        ),
        "1.00x / 1.00x",
    );
    push_single(
        &mut rows,
        "Mean Long / Short / Net Exposure",
        format!(
            "{:+.1}% / {:+.1}% / {:+.1}%",
            st.friction.mean_long_exposure * 100.0,
            st.friction.mean_short_exposure * 100.0,
            st.friction.mean_net_exposure * 100.0
        ),
        format!("{:+.1}% Net", st.friction.mean_net_exposure * 100.0),
        "+100.0% Net",
    );
    push_single(
        &mut rows,
        "Rebalances / Annualized Turnover",
        format!(
            "{} / {:.1}x/yr",
            st.friction.rebalance_count, st.friction.annualized_turnover
        ),
        format!("{:.1}x/yr", st.friction.annualized_turnover),
        "Buy & Hold",
    );
    push_single(
        &mut rows,
        "Annualized Friction Drag / Retention",
        format!(
            "{:.0} bps/yr ({:.0}% kept)",
            st.friction.annualized_cost_drag_bps, st.friction.friction_retention_pct
        ),
        String::from("0 bps/yr"),
        "—",
    );
    push_single(
        &mut rows,
        "Est. Sqrt-Impact Capacity (50% Alpha)",
        fmt_money_compact(st.friction.estimated_capacity_usd),
        String::from("—"),
        "—",
    );

    ReportTable {
        title: String::from("Comprehensive Strategy Performance & Risk Scorecard"),
        headers,
        rows,
    }
}

// ============================================================================
// Event-Driven L3 Microstructure Strategy Backtest Tearsheet Builder
// ============================================================================

/// Configuration metadata for the 5-section Event-Driven L3 Microstructure Strategy Tearsheet.
#[derive(Debug, Clone)]
pub struct L3ReplayReportConfig<'a> {
    /// Replayed symbol name.
    pub symbol: &'a str,
    /// Strategy display title.
    pub strategy_name: &'a str,
    /// Total L3 MBO events replayed.
    pub events_processed: u64,
    /// Total orders submitted.
    pub orders_submitted: u64,
    /// Total passive + aggressive fills.
    pub fill_count: u64,
    /// Fraction of passive Maker fills (`[0, 1]`).
    pub maker_fill_ratio: f64,
    /// Observed in-flight `CancelReject` wire collisions.
    pub cancel_reject_races: u64,
    /// Ending signed lot inventory.
    pub final_inventory_lots: i64,
    /// Queue depletion model name.
    pub queue_model_label: &'a str,
    /// Pre-trade max order lots limit.
    pub max_order_lots: i64,
    /// Pre-trade max position lots collar (`±`).
    pub max_position_lots: i64,
    /// Venue maker fee/rebate bps (`< 0` = rebate).
    pub maker_bps: f64,
    /// Venue taker fee bps.
    pub taker_bps: f64,
    /// Order-entry wire latency (`ns`).
    pub entry_latency_ns: u64,
    /// Order-ack wire latency (`ns`).
    pub ack_latency_ns: u64,
    /// Sampled exchange BBO mid-price path (`$`).
    pub mid_price_series: &'a [f64],
    /// Signed lot inventory path across fills.
    pub inventory_series: &'a [f64],
}

/// Constructs the 5-section Event-Driven L3 Microstructure Strategy Backtest Tearsheet.
#[must_use]
pub fn build_l3_replay_tearsheet(cfg: &L3ReplayReportConfig<'_>, st: &L3TearsheetStats) -> Report {
    let maker_pct = cfg.maker_fill_ratio * 100.0;
    let badges = vec![
        ReportBadge {
            label: String::from("Net MTM PnL"),
            value: fmt_signed_money_exact(st.total_net_pnl_cash),
            tone: if st.total_net_pnl_cash > 0.0 {
                BadgeTone::Pass
            } else {
                BadgeTone::Warn
            },
        },
        ReportBadge {
            label: String::from("Passive Maker Share"),
            value: format!("{maker_pct:.0}%"),
            tone: if maker_pct >= 65.0 {
                BadgeTone::Pass
            } else {
                BadgeTone::Info
            },
        },
        ReportBadge {
            label: String::from("Spread Capture"),
            value: format!("{:+.2} bps", st.mean_spread_capture_bps),
            tone: if st.mean_spread_capture_bps >= 0.0 {
                BadgeTone::Pass
            } else {
                BadgeTone::Warn
            },
        },
        ReportBadge {
            label: String::from("Post-Fill Markout"),
            value: format!("{:+.2} bps", st.mean_markout_bps),
            tone: if st.mean_markout_bps >= -0.5 {
                BadgeTone::Pass
            } else {
                BadgeTone::Warn
            },
        },
        ReportBadge {
            label: String::from("Peak Inventory"),
            value: format!(
                "{} / ±{} lots",
                st.peak_abs_inventory_lots, cfg.max_position_lots
            ),
            tone: if st.peak_abs_inventory_lots <= cfg.max_position_lots {
                BadgeTone::Pass
            } else {
                BadgeTone::Alert
            },
        },
        ReportBadge {
            label: String::from("Queue Physics"),
            value: cfg.queue_model_label.to_owned(),
            tone: BadgeTone::Info,
        },
    ];

    let kpis = vec![
        ReportKpi {
            label: String::from("Net Total PnL"),
            value: fmt_signed_money_exact(st.total_net_pnl_cash),
            subvalue: Some(format!(
                "{:+.2} bps of notional",
                st.net_margin_bps_of_notional
            )),
        },
        ReportKpi {
            label: String::from("Step Sharpe / PF"),
            value: format!("{:.2}", st.step_sharpe_ratio),
            subvalue: Some(format!(
                "PF {:.2}x · {} Round-Trips",
                st.profit_factor, st.round_trips
            )),
        },
        ReportKpi {
            label: String::from("Max Intraday DD"),
            value: format!("−${:.2}", st.max_drawdown_cash),
            subvalue: Some(format!("Final Inv {} lots", cfg.final_inventory_lots)),
        },
        ReportKpi {
            label: String::from("Execution Fills"),
            value: cfg.fill_count.to_string(),
            subvalue: Some(format!(
                "{maker_pct:.0}% Maker · {} lots",
                st.gross_traded_lots
            )),
        },
        ReportKpi {
            label: String::from("Capture / Markout"),
            value: format!("{:+.2} bps", st.mean_spread_capture_bps),
            subvalue: Some(format!("Markout {:+.2} bps", st.mean_markout_bps)),
        },
        ReportKpi {
            label: String::from("OTR & Wire Races"),
            value: format!("{:.1}x OTR", st.order_to_trade_ratio),
            subvalue: Some(format!("{} CancelRejects", cfg.cancel_reject_races)),
        },
    ];

    let pnl_decomp_chart = ReportChart {
        title: String::from("Decomposed Intraday Cumulative PnL ($)"),
        subtitle: String::from(
            "Exact additive decomposition: Net Total = Spread Capture + Inventory Drift + Maker Rebates/Fees",
        ),
        x_labels: st.step_labels.clone(),
        kind: ChartKind::Line,
        series: vec![
            ChartSeries {
                name: String::from("Net Total PnL"),
                values: st.cumulative_net_pnl.clone(),
            },
            ChartSeries {
                name: String::from("Spread Capture Edge"),
                values: st.cumulative_spread_capture.clone(),
            },
            ChartSeries {
                name: String::from("Inventory MTM Drift"),
                values: st.cumulative_inventory_pnl.clone(),
            },
            ChartSeries {
                name: String::from("Maker Rebates / Fees"),
                values: st.cumulative_rebate_fee_pnl.clone(),
            },
        ],
    };

    let pnl_bridge_chart = ReportChart {
        title: String::from("Microstructure PnL Component Bridge ($)"),
        subtitle: String::from(
            "Terminal dollar contribution of spread edge, inventory drift, and rebates",
        ),
        x_labels: vec![
            String::from("Spread Edge"),
            String::from("Inventory MTM"),
            String::from("Rebates/Fees"),
            String::from("Net Total PnL"),
        ],
        kind: ChartKind::PnlBridge,
        series: vec![ChartSeries {
            name: String::from("L3 PnL Bridge"),
            values: vec![
                st.total_spread_capture_cash,
                st.total_inventory_pnl_cash,
                st.total_rebate_fee_cash,
            ],
        }],
    };

    let mid_chart = ReportChart {
        title: format!("{} Exchange BBO Mid-Price Trajectory ($)", cfg.symbol),
        subtitle: String::from(
            "Chronological best-bid/best-ask midpoint across L3 MBO event stream",
        ),
        x_labels: Vec::new(),
        kind: ChartKind::Line,
        series: vec![ChartSeries {
            name: format!("{} BBO Mid", cfg.symbol),
            values: if cfg.mid_price_series.len() >= 2 {
                cfg.mid_price_series.to_vec()
            } else {
                vec![0.0, 0.0]
            },
        }],
    };

    let inv_vals = if cfg.inventory_series.len() >= 2 {
        cfg.inventory_series.to_vec()
    } else {
        vec![0.0, cfg.final_inventory_lots as f64]
    };
    let collar =
        (cfg.max_position_lots as f64).min((st.peak_abs_inventory_lots.max(10) as f64) * 1.6);
    let inv_chart = ReportChart {
        title: String::from("Signed Lot Inventory Trajectory"),
        subtitle: String::from(
            "Real-time net position excursion across passive & aggressive fills",
        ),
        x_labels: st.step_labels.clone(),
        kind: ChartKind::Line,
        series: vec![
            ChartSeries {
                name: String::from("Signed Inventory (lots)"),
                values: inv_vals,
            },
            ChartSeries {
                name: String::from("__REF__:Flat (0)"),
                values: vec![0.0],
            },
            ChartSeries {
                name: String::from("__REF__:+Collar"),
                values: vec![collar],
            },
            ChartSeries {
                name: String::from("__REF__:−Collar"),
                values: vec![-collar],
            },
        ],
    };

    let l3_dd_chart = ReportChart {
        title: String::from("Intraday Underwater Drawdown ($)"),
        subtitle: String::from("Dollar excursion below running intraday PnL high-water mark"),
        x_labels: st.step_labels.clone(),
        kind: ChartKind::Drawdown,
        series: vec![ChartSeries {
            name: String::from("Intraday DD ($)"),
            values: st.underwater_drawdown_cash.clone(),
        }],
    };

    let physics_table = ReportTable {
        title: String::from("FIFO Round-Trip Trade & L3 Microstructure Execution Scorecard"),
        headers: vec![
            String::from("Metric"),
            String::from("Observed"),
            String::from("Benchmark / Configuration"),
        ],
        rows: vec![
            vec![String::from(
                "__SECTION__:Decomposed PnL & Round-Trip Trade Performance",
            )],
            vec![
                String::from("Net Total MTM PnL"),
                fmt_signed_money_exact(st.total_net_pnl_cash),
                format!(
                    "{:+.2} bps of traded notional",
                    st.net_margin_bps_of_notional
                ),
            ],
            vec![
                String::from("Spread Capture / Inventory Drift / Rebates"),
                format!(
                    "{} / {} / {}",
                    fmt_signed_money_exact(st.total_spread_capture_cash),
                    fmt_signed_money_exact(st.total_inventory_pnl_cash),
                    fmt_signed_money_exact(st.total_rebate_fee_cash)
                ),
                String::from("Exact Additive Identity"),
            ],
            vec![
                String::from("Closed FIFO Round-Trips & Win Rate"),
                format!(
                    "{} ({:.1}%)",
                    st.round_trips,
                    st.round_trip_win_rate * 100.0
                ),
                format!(
                    "Streaks: {}W / {}L",
                    st.max_consecutive_wins, st.max_consecutive_losses
                ),
            ],
            vec![
                String::from("Avg Winning / Avg Losing Round-Trip"),
                format!("+${:.2} / −${:.2}", st.avg_win_cash, st.avg_loss_cash),
                format!(
                    "Payoff {:.2}x · Profit Factor {:.2}x",
                    st.payoff_ratio, st.profit_factor
                ),
            ],
            vec![
                String::from("Gross Traded Volume & Notional"),
                format!("{} lots", st.gross_traded_lots),
                format!("Notional {}", fmt_money_compact(st.gross_traded_notional)),
            ],
            vec![String::from(
                "__SECTION__:Queue Position, Wire Latency & Pre-Trade Risk Physics",
            )],
            vec![
                String::from("L3 Events Replayed / Orders Dispatched"),
                format!("{} / {}", cfg.events_processed, cfg.orders_submitted),
                format!(
                    "OTR {:.2}x · Max Order {} lots",
                    st.order_to_trade_ratio, cfg.max_order_lots
                ),
            ],
            vec![
                String::from("Passive Maker Fill Share"),
                format!("{maker_pct:.1}% ({} fills)", cfg.fill_count),
                format!(
                    "Maker {:+.1} bps / Taker {:+.1} bps",
                    cfg.maker_bps, cfg.taker_bps
                ),
            ],
            vec![
                String::from("Instantaneous Capture vs. Post-Fill Markout"),
                format!(
                    "{:+.2} bps / {:+.2} bps",
                    st.mean_spread_capture_bps, st.mean_markout_bps
                ),
                format!(
                    "Adverse Selection {:+.2} bps",
                    st.mean_markout_bps - st.mean_spread_capture_bps
                ),
            ],
            vec![
                String::from("Mean / Peak / Ending Lot Inventory"),
                format!(
                    "{:.1} / {} / {} lots",
                    st.mean_abs_inventory_lots,
                    st.peak_abs_inventory_lots,
                    cfg.final_inventory_lots
                ),
                format!("SEC 15c3-5 Collar ±{} lots", cfg.max_position_lots),
            ],
            vec![
                String::from("Asymmetric Wire Latency & CancelReject Races"),
                format!("{} races", cfg.cancel_reject_races),
                format!(
                    "Entry {} ns · Ack {} ns · {}",
                    cfg.entry_latency_ns, cfg.ack_latency_ns, cfg.queue_model_label
                ),
            ],
        ],
    };

    let max_blotter_rows = 45_usize;
    let blotter_rows: Vec<Vec<String>> = if st.blotter.is_empty() {
        vec![vec![
            String::from("—"),
            String::from("—"),
            String::from("No fills"),
            String::from("—"),
            String::from("—"),
            String::from("—"),
            String::from("—"),
            String::from("0"),
            String::from("0"),
            String::from("$0.00"),
            String::from("$0.00"),
        ]]
    } else {
        st.blotter
            .iter()
            .take(max_blotter_rows)
            .map(|r| {
                vec![
                    r.time_label.clone(),
                    format!("#{}", r.client_order_id),
                    r.side.clone(),
                    r.liquidity.clone(),
                    format!("{:.2}", r.fill_price),
                    format!("{:.3}", r.mid_at_fill),
                    format!("{:+.2} bp", r.spread_capture_bps),
                    r.qty_lots.to_string(),
                    r.post_inventory_lots.to_string(),
                    fmt_signed_money_exact(r.rebate_or_fee_cash),
                    fmt_signed_money_exact(r.cumulative_net_pnl_cash),
                ]
            })
            .collect()
    };
    let blotter_title = if st.blotter.len() > max_blotter_rows {
        format!(
            "Chronological Execution Fill & Position Blotter (Showing first {} of {} fills)",
            max_blotter_rows,
            st.blotter.len()
        )
    } else {
        format!(
            "Chronological Execution Fill & Position Blotter ({} Fills)",
            st.blotter.len()
        )
    };
    let blotter_table = ReportTable {
        title: blotter_title,
        headers: vec![
            String::from("Time"),
            String::from("Order"),
            String::from("Side"),
            String::from("Role"),
            String::from("Fill Px"),
            String::from("BBO Mid"),
            String::from("Capture"),
            String::from("Lots"),
            String::from("Post-Inv"),
            String::from("Rebate/Fee"),
            String::from("Cum Net PnL"),
        ],
        rows: blotter_rows,
    };

    let digest = sha256_short_digest(&format!(
        "l3:{}:{}:{}:{}:{:.4}",
        cfg.symbol, cfg.strategy_name, cfg.events_processed, cfg.fill_count, st.total_net_pnl_cash
    ));

    let sections = vec![
        ReportSection {
            id: String::from("l3-pnl"),
            nav_label: String::from("PnL Attribution"),
            title: String::from("Intraday PnL Decomposition & Component Bridge"),
            subtitle: String::from(
                "Separating passive spread capture from inventory drift and maker/taker fee economics",
            ),
            blocks: vec![
                SectionBlock::Chart(pnl_decomp_chart),
                SectionBlock::Chart(pnl_bridge_chart),
            ],
        },
        ReportSection {
            id: String::from("l3-book"),
            nav_label: String::from("Book & Inventory"),
            title: String::from("Exchange BBO Mid-Price, Inventory Collars & Drawdown"),
            subtitle: String::from(
                "Closed-loop quote skewing, inventory mean-reversion, and intraday dollar drawdown",
            ),
            blocks: vec![
                SectionBlock::Chart(mid_chart),
                SectionBlock::ChartPair(Box::new((inv_chart, l3_dd_chart))),
            ],
        },
        ReportSection {
            id: String::from("l3-physics"),
            nav_label: String::from("Trade & Queue Physics"),
            title: String::from("Round-Trip Trade & Microstructure Queue Scorecard"),
            subtitle: String::from(
                "FIFO round-trip win/loss metrics, queue depletion model, wire latencies, and race diagnostics",
            ),
            blocks: vec![SectionBlock::Table(physics_table)],
        },
        ReportSection {
            id: String::from("l3-blotter"),
            nav_label: String::from("Fill Blotter"),
            title: String::from("Execution Fill & Position Blotter"),
            subtitle: String::from(
                "Fill-by-fill audit trail with instantaneous spread capture, post-trade inventory, and running PnL",
            ),
            blocks: vec![
                SectionBlock::Table(blotter_table),
                SectionBlock::Methodology {
                    title: String::from("L3 Microstructure Simulation Methodology & Provenance"),
                    bullets: vec![
                        format!(
                            "Queue & Matching Physics: Price-Time FIFO slab matching under {} depletion with {} ns order-entry and {} ns ack wire delays.",
                            cfg.queue_model_label, cfg.entry_latency_ns, cfg.ack_latency_ns
                        ),
                        String::from(
                            "Exact MTM Identity: Net Total PnL ≡ Σ sign·(Mid_fill − Px_fill)·Qty + Σ Inv_prev·ΔMid + Σ(MakerRebate − TakerFee).",
                        ),
                    ],
                    digest_hex: digest.clone(),
                },
            ],
        },
    ];

    Report {
        title: format!(
            "{} — {} L3 Backtest Tearsheet",
            cfg.symbol, cfg.strategy_name
        ),
        kicker: String::from("STRATYX L3 MICROSTRUCTURE REPLAY"),
        meta: format!(
            "{} L3 MBO Events | {} | Maker {:+.1} bps / Taker {:+.1} bps",
            cfg.events_processed, cfg.queue_model_label, cfg.maker_bps, cfg.taker_bps
        ),
        kpis,
        charts: Vec::new(),
        tables: Vec::new(),
        badges,
        sections,
        provenance: Some(format!("SHA-256:{digest}")),
    }
}

// ============================================================================
// Multi-Strategy Tournament & Walk-Forward Tearsheet Builders
// ============================================================================

/// Summary row input for [`build_tournament_tearsheet`].
#[derive(Debug, Clone)]
pub struct TournamentCandidateView {
    /// Strategy name.
    pub name: String,
    /// Compounded annualized return (`CAGR`).
    pub cagr: f64,
    /// Annualized volatility.
    pub annual_vol: f64,
    /// Annualized Sharpe ratio.
    pub sharpe: f64,
    /// Probabilistic Sharpe Ratio (`[0, 1]`).
    pub psr: f64,
    /// Multiple-testing Deflated Sharpe Ratio (`[0, 1]`).
    pub dsr: f64,
    /// Sortino ratio.
    pub sortino: f64,
    /// Calmar ratio.
    pub calmar: f64,
    /// Maximum drawdown (`%`).
    pub max_dd_pct: f64,
    /// 99% Historical CVaR (`%`).
    pub cvar_99_pct: f64,
    /// Annualized one-way turnover (`x/yr`).
    pub annual_turnover: f64,
    /// Equity curve (`$`).
    pub equity_curve: Vec<f64>,
    /// Underwater drawdown (`%`, `<= 0`).
    pub drawdown_pct: Vec<f64>,
}

/// Constructs the upgraded Multi-Strategy `DSR & CSCV/PBO` Tournament Tearsheet.
#[must_use]
pub fn build_tournament_tearsheet(
    n_assets: usize,
    n_periods: usize,
    equity_labels: &[String],
    candidates: &[TournamentCandidateView],
    cscv: Option<CscvPboResult>,
    cscv_logits: &[f64],
) -> Report {
    let n_trials = candidates.len();
    let best = candidates
        .iter()
        .max_by(|a, b| a.sharpe.total_cmp(&b.sharpe));
    let pbo_str = cscv.map_or_else(|| String::from("N/A"), |c| format!("{:.1}%", c.pbo * 100.0));
    let start_lbl = equity_labels.first().map_or("Start", String::as_str);
    let end_lbl = equity_labels.last().map_or("End", String::as_str);

    let badges = vec![
        ReportBadge {
            label: String::from("CSCV Overfit (PBO)"),
            value: pbo_str.clone(),
            tone: match cscv {
                Some(c) if c.pbo <= 0.15 => BadgeTone::Pass,
                Some(c) if c.pbo <= 0.35 => BadgeTone::Warn,
                Some(_) => BadgeTone::Alert,
                None => BadgeTone::Info,
            },
        },
        ReportBadge {
            label: String::from("Top Deflated SR"),
            value: best.map_or_else(|| String::from("—"), |b| format!("{:.1}%", b.dsr * 100.0)),
            tone: if best.is_some_and(|b| b.dsr >= 0.85) {
                BadgeTone::Pass
            } else {
                BadgeTone::Info
            },
        },
        ReportBadge {
            label: String::from("Trials Audited"),
            value: format!("{n_trials} Strategies"),
            tone: BadgeTone::Info,
        },
    ];

    let kpis = vec![
        ReportKpi {
            label: String::from("Top Net Sharpe"),
            value: best.map_or_else(|| String::from("—"), |b| format!("{:.2}", b.sharpe)),
            subvalue: best.map(|b| b.name.clone()),
        },
        ReportKpi {
            label: String::from("Top Deflated SR (DSR)"),
            value: best.map_or_else(|| String::from("—"), |b| format!("{:.1}%", b.dsr * 100.0)),
            subvalue: Some(format!("{n_trials} Trials Adjusted")),
        },
        ReportKpi {
            label: String::from("CSCV Overfit (PBO)"),
            value: pbo_str,
            subvalue: cscv.map(|c| format!("{} Symmetric Partitions", c.combinations_evaluated)),
        },
        ReportKpi {
            label: String::from("Top CAGR"),
            value: best.map_or_else(|| String::from("—"), |b| format!("{:+.2}%", b.cagr * 100.0)),
            subvalue: Some(format!("{n_assets} Assets · {n_periods} Bars")),
        },
    ];

    let eq_chart = ReportChart {
        title: String::from("Net-of-Impact Cumulative Equity Curves ($)"),
        subtitle: String::from(
            "All candidate strategies evaluated on identical spread, fee, and square-root market impact",
        ),
        x_labels: equity_labels.to_vec(),
        kind: ChartKind::Line,
        series: candidates
            .iter()
            .map(|c| ChartSeries {
                name: c.name.clone(),
                values: c.equity_curve.clone(),
            })
            .collect(),
    };

    let dd_chart = ReportChart {
        title: String::from("Underwater Drawdown Comparison (%)"),
        subtitle: String::from("Comparative peak-to-valley capital excursions across candidates"),
        x_labels: equity_labels.to_vec(),
        kind: ChartKind::Drawdown,
        series: candidates
            .iter()
            .map(|c| ChartSeries {
                name: c.name.clone(),
                values: c.drawdown_pct.clone(),
            })
            .collect(),
    };

    let scatter_chart = ReportChart {
        title: String::from("Annualized Volatility vs. CAGR Frontier (%)"),
        subtitle: String::from("Net risk-return positioning across all evaluated strategy trials"),
        x_labels: candidates.iter().map(|c| c.name.clone()).collect(),
        kind: ChartKind::Scatter,
        series: vec![
            ChartSeries {
                name: String::from("Ann. Volatility (%)"),
                values: candidates.iter().map(|c| c.annual_vol * 100.0).collect(),
            },
            ChartSeries {
                name: String::from("CAGR (%)"),
                values: candidates.iter().map(|c| c.cagr * 100.0).collect(),
            },
        ],
    };

    let logit_chart = build_logit_histogram_chart(cscv_logits);

    let scorecard = ReportTable {
        title: String::from("Multiple-Testing, Tail-Risk & Performance Scorecard"),
        headers: vec![
            String::from("Strategy"),
            String::from("CAGR"),
            String::from("Ann. Vol"),
            String::from("Sharpe"),
            String::from("PSR"),
            String::from("DSR"),
            String::from("Sortino"),
            String::from("Calmar"),
            String::from("Max DD"),
            String::from("99% CVaR"),
            String::from("Ann. Turn"),
        ],
        rows: candidates
            .iter()
            .map(|c| {
                vec![
                    c.name.clone(),
                    format!("{:+.2}%", c.cagr * 100.0),
                    format!("{:.2}%", c.annual_vol * 100.0),
                    format!("{:.2}", c.sharpe),
                    format!("{:.1}%", c.psr * 100.0),
                    format!("{:.1}%", c.dsr * 100.0),
                    format!("{:.2}", c.sortino),
                    format!("{:.2}", c.calmar),
                    format!("−{:.2}%", c.max_dd_pct),
                    format!("{:.2}%", c.cvar_99_pct),
                    format!("{:.1}x", c.annual_turnover),
                ]
            })
            .collect(),
    };

    let sections = vec![
        ReportSection {
            id: String::from("tourn-score"),
            nav_label: String::from("Scorecard"),
            title: String::from("Multiple-Testing & Risk-Adjusted Scorecard"),
            subtitle: String::from(
                "Bailey & López de Prado Deflated Sharpe Ratio (DSR) and tail-risk comparison",
            ),
            blocks: vec![SectionBlock::Table(scorecard)],
        },
        ReportSection {
            id: String::from("tourn-curves"),
            nav_label: String::from("Equity & Drawdowns"),
            title: String::from("Comparative Growth & Underwater Drawdowns"),
            subtitle: String::from("Side-by-side compounding and drawdown survival"),
            blocks: vec![SectionBlock::Chart(eq_chart), SectionBlock::Chart(dd_chart)],
        },
        ReportSection {
            id: String::from("tourn-pbo"),
            nav_label: String::from("CSCV Overfitting"),
            title: String::from("Risk-Return Frontier & CSCV Overfitting Logit Distribution"),
            subtitle: String::from(
                "Probability of Backtest Overfitting PBO = P(λ ≤ 0) across symmetric train/test partitions",
            ),
            blocks: vec![SectionBlock::ChartPair(Box::new((
                scatter_chart,
                logit_chart,
            )))],
        },
    ];

    Report {
        title: format!("Multi-Strategy Tournament ({n_assets} Assets, {n_trials} Trials)"),
        kicker: String::from("STRATYX ALPHA & OVERFITTING AUDIT"),
        meta: format!("{start_lbl} to {end_lbl} ({n_periods} bars) | Sqrt-Impact + Linear Costs"),
        kpis,
        charts: Vec::new(),
        tables: Vec::new(),
        badges,
        sections,
        provenance: None,
    }
}

/// Summary of one chronological fold for [`build_walk_forward_tearsheet`].
#[derive(Debug, Clone)]
pub struct WalkForwardFoldView {
    /// Display fold name (`"Fold 1"`).
    pub fold_label: String,
    /// Formatted training span (`"2023-01-03 .. 2024-06-28"`).
    pub train_span: String,
    /// Formatted out-of-sample test span (`"2024-07-01 .. 2024-12-31"`).
    pub test_span: String,
    /// Selected in-sample winner label.
    pub winner_label: String,
    /// Winning candidate's In-Sample Sharpe.
    pub in_sample_sharpe: f64,
    /// Realized Out-of-Sample Sharpe of that selected winner.
    pub out_of_sample_sharpe: f64,
}

/// Constructs the multi-section Walk-Forward Out-of-Sample Validation Tearsheet.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn build_walk_forward_tearsheet(
    n_assets: usize,
    n_candidates: usize,
    oos_equity_labels: &[String],
    oos_equity_curve: &[f64],
    oos_drawdown_pct: &[f64],
    mean_is_sharpe: f64,
    stitched_oos_sharpe: f64,
    sharpe_retention_ratio: f64,
    oos_max_dd_pct: f64,
    oos_total_cost_cash: f64,
    folds: &[WalkForwardFoldView],
) -> Report {
    let n_folds = folds.len();
    let ret_pct = sharpe_retention_ratio * 100.0;
    let badges = vec![
        ReportBadge {
            label: String::from("OOS Sharpe Retention"),
            value: format!("{ret_pct:.1}%"),
            tone: if ret_pct >= 65.0 {
                BadgeTone::Pass
            } else if ret_pct >= 35.0 {
                BadgeTone::Warn
            } else {
                BadgeTone::Alert
            },
        },
        ReportBadge {
            label: String::from("Stitched OOS SR"),
            value: format!("{stitched_oos_sharpe:.2}"),
            tone: if stitched_oos_sharpe >= 1.0 {
                BadgeTone::Pass
            } else if stitched_oos_sharpe > 0.0 {
                BadgeTone::Info
            } else {
                BadgeTone::Alert
            },
        },
        ReportBadge {
            label: String::from("Walk-Forward Folds"),
            value: format!("{n_folds} Folds · {n_candidates} Candidates"),
            tone: BadgeTone::Info,
        },
    ];

    let kpis = vec![
        ReportKpi {
            label: String::from("Stitched OOS Sharpe"),
            value: format!("{stitched_oos_sharpe:.2}"),
            subvalue: Some(format!("Mean IS {mean_is_sharpe:.2}")),
        },
        ReportKpi {
            label: String::from("Sharpe Retention"),
            value: format!("{ret_pct:.1}%"),
            subvalue: Some(String::from("OOS / Mean IS")),
        },
        ReportKpi {
            label: String::from("OOS Max Drawdown"),
            value: format!("−{oos_max_dd_pct:.2}%"),
            subvalue: Some(format!("{n_folds} Out-of-Sample Folds")),
        },
        ReportKpi {
            label: String::from("OOS Friction Paid"),
            value: fmt_money_compact(oos_total_cost_cash),
            subvalue: Some(String::from("Includes Fold Hand-offs")),
        },
    ];

    let oos_eq_chart = ReportChart {
        title: String::from("Stitched Out-of-Sample Cumulative Equity ($)"),
        subtitle: String::from(
            "Strictly out-of-sample compounded capital across unseen walk-forward test windows",
        ),
        x_labels: oos_equity_labels.to_vec(),
        kind: ChartKind::Line,
        series: vec![ChartSeries {
            name: String::from("Stitched OOS Equity"),
            values: oos_equity_curve.to_vec(),
        }],
    };
    let oos_dd_chart = ReportChart {
        title: String::from("Out-of-Sample Underwater Drawdown (%)"),
        subtitle: String::from("Peak-to-valley capital excursion across stitched OOS horizon"),
        x_labels: oos_equity_labels.to_vec(),
        kind: ChartKind::Drawdown,
        series: vec![ChartSeries {
            name: String::from("OOS Drawdown"),
            values: oos_drawdown_pct.to_vec(),
        }],
    };
    let fold_bar_chart = ReportChart {
        title: String::from("Per-Fold In-Sample vs. Out-of-Sample Sharpe"),
        subtitle: String::from(
            "Fold-by-fold decay audit comparing fitted IS winner against realized OOS",
        ),
        x_labels: folds.iter().map(|f| f.fold_label.clone()).collect(),
        kind: ChartKind::Bar,
        series: vec![
            ChartSeries {
                name: String::from("In-Sample Winner SR"),
                values: folds.iter().map(|f| f.in_sample_sharpe).collect(),
            },
            ChartSeries {
                name: String::from("Out-of-Sample Realized SR"),
                values: folds.iter().map(|f| f.out_of_sample_sharpe).collect(),
            },
        ],
    };
    let deg_scatter = ReportChart {
        title: String::from("In-Sample → Out-of-Sample Sharpe Degradation Vectors"),
        subtitle: String::from(
            "Hollow circles (IS) → solid circles (OOS) across walk-forward folds",
        ),
        x_labels: folds
            .iter()
            .map(|f| format!("{} ({})", f.fold_label, f.winner_label))
            .collect(),
        kind: ChartKind::Scatter,
        series: vec![
            ChartSeries {
                name: String::from("Fold Index"),
                values: (0..folds.len()).map(|i| (i + 1) as f64).collect(),
            },
            ChartSeries {
                name: String::from("In-Sample SR"),
                values: folds.iter().map(|f| f.in_sample_sharpe).collect(),
            },
            ChartSeries {
                name: String::from("Fold Index OOS"),
                values: (0..folds.len()).map(|i| (i + 1) as f64 + 0.18).collect(),
            },
            ChartSeries {
                name: String::from("Out-of-Sample SR"),
                values: folds.iter().map(|f| f.out_of_sample_sharpe).collect(),
            },
        ],
    };

    let fold_table = ReportTable {
        title: String::from("Chronological Walk-Forward Fold Selection & OOS Retention"),
        headers: vec![
            String::from("Fold"),
            String::from("Train Window"),
            String::from("OOS Test Window"),
            String::from("Selected Winner"),
            String::from("IS SR"),
            String::from("OOS SR"),
        ],
        rows: folds
            .iter()
            .map(|f| {
                vec![
                    f.fold_label.clone(),
                    f.train_span.clone(),
                    f.test_span.clone(),
                    f.winner_label.clone(),
                    format!("{:.2}", f.in_sample_sharpe),
                    format!("{:.2}", f.out_of_sample_sharpe),
                ]
            })
            .collect(),
    };

    let sections = vec![
        ReportSection {
            id: String::from("wf-oos"),
            nav_label: String::from("OOS Growth"),
            title: String::from("Stitched Out-of-Sample Growth & Drawdowns"),
            subtitle: String::from(
                "Zero-lookahead performance across sequential unseen test folds",
            ),
            blocks: vec![
                SectionBlock::Chart(oos_eq_chart),
                SectionBlock::Chart(oos_dd_chart),
            ],
        },
        ReportSection {
            id: String::from("wf-decay"),
            nav_label: String::from("IS → OOS Decay"),
            title: String::from("In-Sample to Out-of-Sample Sharpe Retention"),
            subtitle: String::from("Visualizing parameter decay and regime stability per fold"),
            blocks: vec![SectionBlock::ChartPair(Box::new((
                fold_bar_chart,
                deg_scatter,
            )))],
        },
        ReportSection {
            id: String::from("wf-folds"),
            nav_label: String::from("Fold Audit"),
            title: String::from("Chronological Fold Breakdown"),
            subtitle: String::from("Exact train/test partitions and selected model performance"),
            blocks: vec![SectionBlock::Table(fold_table)],
        },
    ];

    Report {
        title: format!("Walk-Forward Out-of-Sample Validation ({n_folds} Folds)"),
        kicker: String::from("STRATYX WALK-FORWARD VALIDATION"),
        meta: format!(
            "{n_assets} Assets | {} OOS Bars | {n_candidates} Candidates",
            oos_equity_curve.len().saturating_sub(1)
        ),
        kpis,
        charts: Vec::new(),
        tables: Vec::new(),
        badges,
        sections,
        provenance: None,
    }
}

fn build_logit_histogram_chart(logits: &[f64]) -> ReportChart {
    let n_bins = 14_usize;
    if logits.is_empty() {
        return ReportChart {
            title: String::from("CSCV Overfitting Logit (λ) Distribution"),
            subtitle: String::from("Requires ≥ 2 trials and ≥ 8 periods"),
            x_labels: vec![String::from("0.0")],
            kind: ChartKind::Histogram,
            series: vec![ChartSeries {
                name: String::from("Partitions"),
                values: vec![0.0],
            }],
        };
    }
    let min_l = logits.iter().copied().fold(-1.5_f64, f64::min) - 0.1;
    let max_l = logits.iter().copied().fold(1.5_f64, f64::max) + 0.1;
    let span = (max_l - min_l).max(0.5);
    let bw = span / (n_bins as f64);
    let mut counts = vec![0.0_f64; n_bins];
    for &lv in logits {
        let idx = (((lv - min_l) / bw).floor() as isize).clamp(0, (n_bins - 1) as isize) as usize;
        counts[idx] += 1.0;
    }
    let centers: Vec<String> = (0..n_bins)
        .map(|b| format!("{:+.2}", min_l + (b as f64 + 0.5) * bw))
        .collect();

    ReportChart {
        title: String::from("CSCV Overfitting Logit (λ) Distribution"),
        subtitle: String::from(
            "Partitions left of λ = 0 indicate In-Sample winners underperforming OOS",
        ),
        x_labels: centers,
        kind: ChartKind::Histogram,
        series: vec![
            ChartSeries {
                name: String::from("CSCV Partitions"),
                values: counts,
            },
            ChartSeries {
                name: String::new(),
                values: Vec::new(),
            },
            ChartSeries {
                name: String::from("λ = 0 Overfit Boundary"),
                values: vec![0.0],
            },
        ],
    }
}

fn fmt_money_compact(val: f64) -> String {
    let abs = val.abs();
    let sign = if val < -1e-9 { "−" } else { "" };
    if abs >= 1_000_000.0 {
        format!("{sign}${:.2}M", abs / 1_000_000.0)
    } else if abs >= 10_000.0 {
        format!("{sign}${:.1}K", abs / 1_000.0)
    } else {
        format!("{sign}${abs:.0}")
    }
}

fn fmt_signed_money(val: f64) -> String {
    let abs = val.abs();
    let sign = if val < -1e-9 { "−" } else { "+" };
    if abs >= 1_000_000.0 {
        format!("{sign}${:.2}M", abs / 1_000_000.0)
    } else if abs >= 10_000.0 {
        format!("{sign}${:.1}K", abs / 1_000.0)
    } else {
        format!("{sign}${abs:.0}")
    }
}

fn fmt_signed_money_exact(val: f64) -> String {
    if val < -1e-9 {
        format!("−${:.2}", val.abs())
    } else {
        format!("+${val:.2}")
    }
}
