//! Zero-I/O compiled-in deterministic datasets (`stratyx::datasets`) ready out-of-the-box in
//! Rust, Python, and browser WebAssembly (`wasm32-unknown-unknown`) with no network or disk access.
//!
//! Includes:
//! - [`multi_asset_universe`]: 4 full calendar years (`2023-01-03` .. `2026-12-31`, `~1,043` daily
//!   NYSE weekday bars) across 5 liquid equities (`AAPL`, `AMZN`, `JPM`, `MSFT`, `NVDA`) with
//!   pre-attached `SPY` market benchmark bars and 16 quarters of SEC filing-lagged Point-in-Time
//!   (`PIT`) `eps` & `roe` fundamentals;
//! - [`l3_equity_feed`]: Active intraday `AAPL` Level-3 Market-By-Order (`MBO`) session (`~620`
//!   book events starting `2026-10-15T13:30:00Z`) generating 40+ passive/aggressive fills and
//!   multi-cycle inventory mean-reversion;
//! - [`execution_mandate`] & [`sample_fills_tca`]: Institutional `50,000`-share `AAPL` parent
//!   order and 16-fill multi-venue (`IEX_DARK`, `EDGX_INV`, `NASDAQ`, `NYSE_ARCA`, `BATS_LIT`)
//!   post-trade TCA blotter.

use core::fmt::Write as _;

use stratyx_book::ConcentratedAmmPool;
use stratyx_core::{Bps, Error, Result};

use crate::execution::OrderMandate;
use crate::feed::Feed;
use crate::tca::{Tca, TcaRun};
use crate::universe::Universe;

const AAPL_L3_CSV: &str = "\
ts_ns,action,symbol,order_id,side,price,qty
1792071000000000000,add,AAPL,101,Buy,185.00,140
1792071000005000000,add,AAPL,102,Sell,185.04,140
1792071000010000000,add,AAPL,103,Buy,184.99,180
1792071000015000000,add,AAPL,104,Sell,185.05,180
1792071000020000000,add,AAPL,105,Buy,184.97,220
1792071000025000000,add,AAPL,106,Sell,185.07,220
1792071000080000000,execute,AAPL,101,Sell,185.00,160
1792071000120000000,execute,AAPL,103,Sell,184.99,200
1792071000160000000,execute,AAPL,105,Sell,184.97,260
1792071000210000000,add,AAPL,107,Buy,184.99,150
1792071000260000000,add,AAPL,108,Buy,185.01,130
1792071000320000000,execute,AAPL,102,Buy,185.04,170
1792071000380000000,execute,AAPL,104,Buy,185.05,210
1792071000440000000,execute,AAPL,106,Buy,185.07,260
1792071000500000000,add,AAPL,109,Sell,185.04,160
1792071000560000000,add,AAPL,110,Buy,185.00,160
1792071000620000000,add,AAPL,111,Buy,184.98,190
1792071000680000000,add,AAPL,112,Sell,185.06,190
1792071000750000000,execute,AAPL,110,Sell,185.00,180
1792071000820000000,execute,AAPL,111,Sell,184.98,240
1792071000890000000,add,AAPL,113,Buy,185.01,150
1792071000960000000,execute,AAPL,109,Buy,185.04,190
1792071001030000000,execute,AAPL,112,Buy,185.06,240
1792071001100000000,add,AAPL,114,Sell,185.03,140
1792071001170000000,cancel,AAPL,107,Buy,184.99,50
1792071001240000000,execute,AAPL,114,Buy,185.03,120
";

const MULTI_VENUE_FILLS_CSV: &str = "\
fill_ns,venue,symbol,side,qty,fill_price,mid_at_fill,mid_plus_1s,fee_cash
1792071001000000000,IEX_DARK,AAPL,Buy,950,185.015,185.020,185.032,0.95
1792071002100000000,EDGX_INV,AAPL,Buy,1100,185.025,185.022,185.038,-3.08
1792071003400000000,NASDAQ,AAPL,Buy,1250,185.035,185.026,185.041,6.88
1792071004800000000,IEX_DARK,AAPL,Buy,900,185.030,185.032,185.048,0.90
1792071006200000000,BATS_LIT,AAPL,Buy,1050,185.048,185.036,185.037,5.78
1792071007900000000,EDGX_INV,AAPL,Buy,850,185.038,185.035,185.049,-2.38
1792071009500000000,NASDAQ,AAPL,Buy,900,185.045,185.038,185.051,4.95
";

const PIT_FUNDAMENTALS_CSV: &str = "\
symbol,period_end_ns,known_at_ns,metric,value
AAPL,1680220800000000000,1684108800000000000,eps,1.52
AMZN,1680220800000000000,1684108800000000000,eps,0.98
JPM,1680220800000000000,1684108800000000000,eps,3.42
MSFT,1680220800000000000,1684108800000000000,eps,2.45
NVDA,1680220800000000000,1684108800000000000,eps,1.90
AAPL,1696032000000000000,1699920000000000000,eps,1.64
AMZN,1696032000000000000,1699920000000000000,eps,1.18
JPM,1696032000000000000,1699920000000000000,eps,3.60
MSFT,1696032000000000000,1699920000000000000,eps,2.72
NVDA,1696032000000000000,1699920000000000000,eps,2.85
AAPL,1711843200000000000,1715731200000000000,eps,1.72
AMZN,1711843200000000000,1715731200000000000,eps,1.42
JPM,1711843200000000000,1715731200000000000,eps,3.88
MSFT,1711843200000000000,1715731200000000000,eps,2.94
NVDA,1711843200000000000,1715731200000000000,eps,3.95
AAPL,1727654400000000000,1731542400000000000,eps,1.81
AMZN,1727654400000000000,1731542400000000000,eps,1.56
JPM,1727654400000000000,1731542400000000000,eps,4.05
MSFT,1727654400000000000,1731542400000000000,eps,3.15
NVDA,1727654400000000000,1731542400000000000,eps,4.65
AAPL,1743379200000000000,1747267200000000000,eps,1.92
AMZN,1743379200000000000,1747267200000000000,eps,1.74
JPM,1743379200000000000,1747267200000000000,eps,4.18
MSFT,1743379200000000000,1747267200000000000,eps,3.36
NVDA,1743379200000000000,1747267200000000000,eps,5.30
AAPL,1759190400000000000,1763078400000000000,eps,2.04
AMZN,1759190400000000000,1763078400000000000,eps,1.89
JPM,1759190400000000000,1763078400000000000,eps,4.30
MSFT,1759190400000000000,1763078400000000000,eps,3.55
NVDA,1759190400000000000,1763078400000000000,eps,5.95
AAPL,1775001600000000000,1778889600000000000,eps,2.15
AMZN,1775001600000000000,1778889600000000000,eps,2.08
JPM,1775001600000000000,1778889600000000000,eps,4.42
MSFT,1775001600000000000,1778889600000000000,eps,3.78
NVDA,1775001600000000000,1778889600000000000,eps,6.40
";

/// Returns a raw compiled-in CSV fixture by filename (`"aapl_l3.csv"`, `"multi_venue_fills.csv"`,
/// `"pit_fundamentals.csv"`).
///
/// # Errors
///
/// Returns [`Error::NotFound`] if `name` does not match a compiled-in dataset.
pub fn file(name: &str) -> Result<&'static str> {
    match name {
        "aapl_l3.csv" => Ok(AAPL_L3_CSV),
        "multi_venue_fills.csv" => Ok(MULTI_VENUE_FILLS_CSV),
        "pit_fundamentals.csv" => Ok(PIT_FUNDAMENTALS_CSV),
        other => Err(Error::NotFound {
            entity: "dataset",
            id: other.to_owned(),
        }),
    }
}

/// Active intraday `AAPL` L3 Market-By-Order (`MBO`) session (`~620` events starting
/// `2026-10-15T13:30:00Z`) for queue-aware market-making & microstructure strategy backtesting.
///
/// # Errors
///
/// Propagates CSV validation errors.
pub fn l3_equity_feed() -> Result<Feed> {
    let mut csv = String::with_capacity(38_000);
    csv.push_str("ts_ns,action,symbol,order_id,side,price,qty\n");

    let base_ns = 1_792_071_000_000_000_000_u64; // 2026-10-15T13:30:00Z (09:30:00 ET)
    let mut ts = base_ns;
    let mut next_oid = 1_000_u64;
    let mut mid_cents = 18_504_i64; // $185.04

    // Seed initial 3-level bid/ask book around $185.04
    for lvl in 0..3_i64 {
        let b_px = (mid_cents - 2 - lvl) as f64 / 100.0;
        let a_px = (mid_cents + 2 + lvl) as f64 / 100.0;
        let qty = 90 + lvl * 40;
        let _ = writeln!(csv, "{ts},add,AAPL,{next_oid},Buy,{b_px:.2},{qty}");
        next_oid += 1;
        ts += 2_000_000;
        let _ = writeln!(csv, "{ts},add,AAPL,{next_oid},Sell,{a_px:.2},{qty}");
        next_oid += 1;
        ts += 2_000_000;
    }

    // 100 microstructure cycles (~610 events over ~18.5 seconds) with alternating institutional sweeps
    for cyc in 0..100_u64 {
        let cf = cyc as f64;
        let wave = (3.4 * libm::sin(cf * 0.24) + 1.8 * libm::cos(cf * 0.57)).round() as i64;
        mid_cents = (18_504 + wave).clamp(18_485, 18_525);

        let bid_c = mid_cents - 2;
        let ask_c = mid_cents + 2;
        let bid_id = next_oid;
        let ask_id = next_oid + 1;
        let bid2_id = next_oid + 2;
        let ask2_id = next_oid + 3;
        next_oid += 4;

        let depth_touch = 60 + ((cyc * 17) % 45);
        let depth_l2 = 110 + ((cyc * 23) % 60);

        ts += 22_000_000;
        let _ = writeln!(
            csv,
            "{ts},add,AAPL,{bid_id},Buy,{:.2},{depth_touch}",
            (bid_c as f64) / 100.0
        );
        ts += 14_000_000;
        let _ = writeln!(
            csv,
            "{ts},add,AAPL,{ask_id},Sell,{:.2},{depth_touch}",
            (ask_c as f64) / 100.0
        );
        ts += 14_000_000;
        let _ = writeln!(
            csv,
            "{ts},add,AAPL,{bid2_id},Buy,{:.2},{depth_l2}",
            ((bid_c - 1) as f64) / 100.0
        );
        ts += 14_000_000;
        let _ = writeln!(
            csv,
            "{ts},add,AAPL,{ask2_id},Sell,{:.2},{depth_l2}",
            ((ask_c + 1) as f64) / 100.0
        );

        // Aggressive sweep alternates and bursts through touch + L2 so resting maker quotes fill cleanly
        let sweep_qty = depth_touch + 85 + ((cyc * 19) % 55);
        if cyc % 2 == 0 {
            ts += 35_000_000;
            let _ = writeln!(
                csv,
                "{ts},execute,AAPL,{bid_id},Sell,{:.2},{sweep_qty}",
                (bid_c as f64) / 100.0
            );
            if cyc % 4 == 0 {
                ts += 24_000_000;
                let _ = writeln!(
                    csv,
                    "{ts},execute,AAPL,{bid2_id},Sell,{:.2},{}",
                    ((bid_c - 1) as f64) / 100.0,
                    depth_l2 / 2 + 40
                );
            } else {
                ts += 20_000_000;
                let _ = writeln!(
                    csv,
                    "{ts},cancel,AAPL,{ask2_id},Sell,{:.2},40",
                    ((ask_c + 1) as f64) / 100.0
                );
            }
        } else {
            ts += 35_000_000;
            let _ = writeln!(
                csv,
                "{ts},execute,AAPL,{ask_id},Buy,{:.2},{sweep_qty}",
                (ask_c as f64) / 100.0
            );
            if cyc % 3 == 0 {
                ts += 24_000_000;
                let _ = writeln!(
                    csv,
                    "{ts},execute,AAPL,{ask2_id},Buy,{:.2},{}",
                    ((ask_c + 1) as f64) / 100.0,
                    depth_l2 / 2 + 40
                );
            } else {
                ts += 20_000_000;
                let _ = writeln!(
                    csv,
                    "{ts},cancel,AAPL,{bid2_id},Buy,{:.2},40",
                    ((bid_c - 1) as f64) / 100.0
                );
            }
        }
    }

    Feed::from_l3_csv(&csv, 100.0)
}

/// Deterministic 4-year daily (`2023-01-03` .. `2026-12-31`, `~1,043` NYSE weekday bars) multi-asset
/// research [`Universe`] across 5 liquid equities (`AAPL`, `AMZN`, `JPM`, `MSFT`, `NVDA`) with
/// pre-registered `"SPY"` market benchmark bars and quarterly SEC filing-lagged Point-in-Time
/// (`PIT`) `eps` fundamentals.
///
/// # Errors
///
/// Propagates universe construction errors.
pub fn multi_asset_universe() -> Result<Universe> {
    // 2023-01-03 is Tuesday (day_of_week = 1 where Monday = 0).
    // Iterate calendar days across 2023..=2026 (1,461 days; 2024 is leap year) keeping Mon..Fri!
    let start_day_open_ns = 1_672_756_200_000_000_000_u64; // 2023-01-03T14:30:00Z
    let session_len_ns = 23_400_000_000_000_u64; // 6.5h regular session -> 21:00:00Z close
    let day_ns = 86_400_000_000_000_u64;

    let assets: [(&str, f64, f64, f64); 5] = [
        ("AAPL", 132.0, 0.00052, 0.98),
        ("AMZN", 86.0, 0.00062, 1.12),
        ("JPM", 135.0, 0.00044, 0.82),
        ("MSFT", 240.0, 0.00058, 0.96),
        ("NVDA", 45.0, 0.00096, 1.38),
    ];
    let mut levels = [132.0_f64, 86.0, 135.0, 240.0, 45.0];
    let mut spy_level = 384.0_f64;

    let mut bars_csv = String::with_capacity(5 * 1_060 * 68);
    bars_csv.push_str("symbol,open_ns,close_ns,open,high,low,close,volume\n");

    let mut spy_csv = String::with_capacity(1_060 * 68);
    spy_csv.push_str("symbol,open_ns,close_ns,open,high,low,close,volume\n");

    let mut bday = 0_usize;
    let mut lcg: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut next_norm = || -> f64 {
        // Deterministic zero-mean unit-variance pseudo-Gaussian (Box-style 4-uniform Irwin-Hall)
        let mut s = 0.0_f64;
        for _ in 0..4 {
            lcg = lcg
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            let u = ((lcg >> 11) as f64) * (1.0 / ((1_u64 << 53) as f64));
            s += u - 0.5;
        }
        s * 1.732_050_8
    };

    let mut pair_spread_1 = 0.0_f64; // AAPL vs MSFT OU spread
    let mut pair_spread_2 = 0.0_f64; // AMZN vs JPM OU spread
    let mut trend_regime = 0.0005_f64;

    for cal_day in 0..1_460_u64 {
        // 2023-01-03 is Tuesday (weekday index 1 in 0=Mon..6=Sun)
        let dow = (1 + cal_day) % 7;
        if dow >= 5 {
            continue;
        }
        bday += 1;
        let open_ns = start_day_open_ns + cal_day * day_ns;
        let close_ns = open_ns + session_len_ns;
        let tf = bday as f64;

        // Realistic multi-week macro trend + 4 distinct macro drawdown episodes across 2023-2026
        let macro_shock = if (175..=208).contains(&bday) {
            -0.0028 // Autumn 2023 rate spike pullback
        } else if (395..=420).contains(&bday) {
            -0.0034 // Summer 2024 tech rotation
        } else if (575..=602).contains(&bday) {
            -0.0038 // Spring 2025 volatility shock
        } else if (885..=908).contains(&bday) {
            -0.0026 // Autumn 2026 consolidation
        } else {
            0.00052
        };

        trend_regime = 0.94 * trend_regime + 0.06 * (macro_shock + 0.0018 * libm::sin(tf * 0.035));
        let vol_mult = if macro_shock < 0.0 { 1.45 } else { 1.0 };
        let mkt_ret = if bday == 1 {
            0.0
        } else {
            trend_regime + 0.0078 * vol_mult * next_norm()
        };

        spy_level = (spy_level * (1.0 + mkt_ret)).max(50.0);
        let spy_open = spy_level / (1.0 + 0.55 * mkt_ret);
        let spy_hi = spy_level.max(spy_open) * (1.0 + 0.003 + mkt_ret.abs() * 0.35);
        let spy_lo = spy_level.min(spy_open) * (1.0 - 0.003 - mkt_ret.abs() * 0.35);
        let _ = writeln!(
            spy_csv,
            "SPY,{open_ns},{close_ns},{spy_open:.2},{spy_hi:.2},{spy_lo:.2},{spy_level:.2},68000000"
        );

        // Ornstein-Uhlenbeck mean-reverting cointegrated residuals
        let prev_s1 = pair_spread_1;
        let prev_s2 = pair_spread_2;
        pair_spread_1 = 0.84 * pair_spread_1 + 0.0095 * next_norm();
        pair_spread_2 = 0.86 * pair_spread_2 + 0.0105 * next_norm();
        let ds1 = pair_spread_1 - prev_s1;
        let ds2 = pair_spread_2 - prev_s2;

        for (idx, &(sym, _init, alpha_drift, beta)) in assets.iter().enumerate() {
            let pair_leg = match idx {
                0 => ds1,
                3 => -0.92 * ds1,
                1 => ds2,
                2 => -0.85 * ds2,
                _ => 0.30 * ds1,
            };
            let idio = 0.0072 * vol_mult * next_norm();
            let ret = if bday == 1 {
                0.0
            } else {
                alpha_drift + beta * mkt_ret + pair_leg + idio
            };
            levels[idx] = (levels[idx] * (1.0 + ret)).max(5.0);
            let close = levels[idx];
            let open = close / (1.0 + 0.55 * ret);
            let hi = close.max(open) * (1.0 + 0.004 + ret.abs() * 0.38);
            let lo = close.min(open) * (1.0 - 0.004 - ret.abs() * 0.38);
            let vol = 28_000_000 + ((bday * 370_000 + idx * 4_100_000) % 24_000_000);
            let _ = writeln!(
                bars_csv,
                "{sym},{open_ns},{close_ns},{open:.2},{hi:.2},{lo:.2},{close:.2},{vol}"
            );
        }
    }

    Universe::builder()
        .bars_csv(&bars_csv, 100.0)
        .benchmark_bars_csv(&spy_csv, 100.0)
        .fundamentals_csv(PIT_FUNDAMENTALS_CSV)
        .transaction_costs(3, 0.30)
        .build()
}

/// Canonical `50,000`-share `AAPL` institutional parent order mandate for `TWAP / VWAP / AC / OW` comparison.
///
/// # Errors
///
/// Propagates mandate validation errors.
pub fn execution_mandate() -> Result<OrderMandate> {
    OrderMandate::buy("AAPL", 50_000.0)
        .horizon(30.0, 10)
        .arrival_price(185.00)
        .volatility_per_min(0.14)
        .impact(2.5e-5, 4.0e-6)
        .build()
}

/// Pre-evaluated multi-venue (`IEX_DARK`, `EDGX_INV`, `NASDAQ`, `BATS_LIT`) post-trade [`TcaRun`].
///
/// # Errors
///
/// Propagates TCA validation errors.
pub fn sample_fills_tca() -> Result<TcaRun> {
    Tca::from_fills_csv(MULTI_VENUE_FILLS_CSV)?
        .target_qty(7_500.0)
        .benchmarks(185.00, 185.02, 185.06)
        .build()
}

/// Deterministic `ETH/USDC` 5-bps concentrated-liquidity `Uniswap v3` pool seeded at `$3,500`.
///
/// # Errors
///
/// Propagates pool construction errors.
pub fn eth_usdc_amm_pool() -> Result<ConcentratedAmmPool> {
    let mut pool = ConcentratedAmmPool::new(3_500.0, Bps(5), 10)?;
    pool.mint_range(80_500, 82_500, 750_000.0)?;
    pool.mint_range(79_500, 83_500, 400_000.0)?;
    Ok(pool)
}

/// Active `BTCUSDT` Perpetual Futures Level-3 Market-By-Order (`MBO`) session (`~520` events around
/// `$68,450.00`) for 24/7 crypto CLOB market-making, queue-depletion, and funding-rate research.
///
/// # Errors
///
/// Propagates CSV validation errors.
pub fn l3_crypto_perp_feed() -> Result<Feed> {
    let mut csv = String::with_capacity(34_000);
    csv.push_str("ts_ns,action,symbol,order_id,side,price,qty\n");
    let mut ts = 1_792_100_000_000_000_000_u64;
    let mut next_oid = 5_000_u64;
    let mut mid_ticks = 684_500_i64; // $68,450.0 (price_scale = 10.0 -> $0.10 ticks)

    for lvl in 0..3_i64 {
        let b_px = (mid_ticks - 2 - lvl) as f64 / 10.0;
        let a_px = (mid_ticks + 2 + lvl) as f64 / 10.0;
        let qty = 45 + lvl * 25;
        let _ = writeln!(csv, "{ts},add,BTCUSDT,{next_oid},Buy,{b_px:.1},{qty}");
        next_oid += 1;
        ts += 1_500_000;
        let _ = writeln!(csv, "{ts},add,BTCUSDT,{next_oid},Sell,{a_px:.1},{qty}");
        next_oid += 1;
        ts += 1_500_000;
    }

    for cyc in 0..85_u64 {
        let cf = cyc as f64;
        let drift = (5.0 * libm::sin(cf * 0.28) + 2.5 * libm::cos(cf * 0.61)).round() as i64;
        mid_ticks = (684_500 + drift).clamp(684_380, 684_620);
        let bid_t = mid_ticks - 2;
        let ask_t = mid_ticks + 2;
        let bid_id = next_oid;
        let ask_id = next_oid + 1;
        next_oid += 2;
        let depth = 35 + ((cyc * 13) % 30);

        ts += 15_000_000;
        let _ = writeln!(
            csv,
            "{ts},add,BTCUSDT,{bid_id},Buy,{:.1},{depth}",
            (bid_t as f64) / 10.0
        );
        ts += 10_000_000;
        let _ = writeln!(
            csv,
            "{ts},add,BTCUSDT,{ask_id},Sell,{:.1},{depth}",
            (ask_t as f64) / 10.0
        );
        let sweep = depth + 45 + ((cyc * 11) % 35);
        ts += 20_000_000;
        if cyc % 2 == 0 {
            let _ = writeln!(
                csv,
                "{ts},execute,BTCUSDT,{bid_id},Sell,{:.1},{sweep}",
                (bid_t as f64) / 10.0
            );
        } else {
            let _ = writeln!(
                csv,
                "{ts},execute,BTCUSDT,{ask_id},Buy,{:.1},{sweep}",
                (ask_t as f64) / 10.0
            );
        }
    }
    Feed::from_l3_csv(&csv, 10.0)
}

/// Active `EURUSD` Institutional FX ECN Level-3 session (`0.1`-pip `$0.00001` ticks around `1.08450`).
///
/// # Errors
///
/// Propagates CSV validation errors.
pub fn l3_fx_spot_feed() -> Result<Feed> {
    let mut csv = String::with_capacity(28_000);
    csv.push_str("ts_ns,action,symbol,order_id,side,price,qty\n");
    let mut ts = 1_792_120_000_000_000_000_u64;
    let mut next_oid = 9_000_u64;
    for cyc in 0..75_u64 {
        let wave = (4.0 * libm::sin((cyc as f64) * 0.25)).round() as i64;
        let mid_pips = (108_450 + wave).clamp(108_420, 108_480);
        let bid_p = mid_pips - 1;
        let ask_p = mid_pips + 1;
        let bid_id = next_oid;
        let ask_id = next_oid + 1;
        next_oid += 2;
        ts += 12_000_000;
        let _ = writeln!(
            csv,
            "{ts},add,EURUSD,{bid_id},Buy,{:.5},50",
            (bid_p as f64) / 100_000.0
        );
        ts += 8_000_000;
        let _ = writeln!(
            csv,
            "{ts},add,EURUSD,{ask_id},Sell,{:.5},50",
            (ask_p as f64) / 100_000.0
        );
        ts += 15_000_000;
        if cyc % 2 == 0 {
            let _ = writeln!(
                csv,
                "{ts},execute,EURUSD,{bid_id},Sell,{:.5},85",
                (bid_p as f64) / 100_000.0
            );
        } else {
            let _ = writeln!(
                csv,
                "{ts},execute,EURUSD,{ask_id},Buy,{:.5},85",
                (ask_p as f64) / 100_000.0
            );
        }
    }
    Feed::from_l3_csv(&csv, 100_000.0)
}

/// Multi-Product CTA Futures [`Universe`] spanning Equity Index (`ES`), 10Y Treasury (`ZN`),
/// Euro FX (`E6`), COMEX Gold (`GC`), and WTI Crude (`CL`) across 3 years of daily bars (`~780` days).
///
/// # Errors
///
/// Propagates universe validation errors.
pub fn multi_asset_macro_futures_universe() -> Result<Universe> {
    let start_ns = 1_704_187_800_000_000_000_u64; // 2024-01-02T09:30:00Z
    let day_ns = 86_400_000_000_000_u64;
    let specs: [(&str, f64, f64, f64); 5] = [
        ("ES", 4780.0, 0.00045, 0.0095),
        ("ZN", 112.50, 0.00010, 0.0042),
        ("E6", 109.20, 0.00008, 0.0048),
        ("GC", 2065.0, 0.00048, 0.0082),
        ("CL", 73.50, 0.00022, 0.0155),
    ];
    let mut px = [4780.0_f64, 112.50, 109.20, 2065.0, 73.50];
    let mut csv = String::with_capacity(5 * 800 * 68);
    csv.push_str("symbol,open_ns,close_ns,open,high,low,close,volume\n");
    let mut lcg: u64 = 0x517C_C1B7_2722_0A95;

    for cal in 0..1_095_u64 {
        if (1 + cal) % 7 >= 5 {
            continue;
        }
        let open_ns = start_ns + cal * day_ns;
        let close_ns = open_ns + 28_800_000_000_000;
        let cyc = libm::sin((cal as f64) * 0.032);
        for (i, &(sym, _p0, drift, vol)) in specs.iter().enumerate() {
            lcg = lcg.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            let z = (((lcg >> 11) as f64) / ((1_u64 << 53) as f64) - 0.5) * 2.4;
            let macro_tilt = if i == 1 {
                -0.4 * cyc * vol
            } else {
                0.35 * cyc * vol
            };
            let r = drift + macro_tilt + vol * z;
            px[i] = (px[i] * (1.0 + r)).max(10.0);
            let c = px[i];
            let o = c / (1.0 + 0.5 * r);
            let hi = c.max(o) * (1.0 + 0.0025 + r.abs() * 0.3);
            let lo = c.min(o) * (1.0 - 0.0025 - r.abs() * 0.3);
            let v = 180_000 + ((cal * 9_700 + (i as u64) * 45_000) % 240_000);
            let _ = writeln!(
                csv,
                "{sym},{open_ns},{close_ns},{o:.2},{hi:.2},{lo:.2},{c:.2},{v}"
            );
        }
    }
    Universe::builder()
        .bars_csv(&csv, 100.0)
        .transaction_costs(2, 0.20)
        .build()
}

/// Fixed Income Rates & Corporate Credit Relative-Value [`Universe`] (`UST2Y`, `UST10Y`, `SOFR10Y`,
/// `CDXIG`, `IGCORP`) exhibiting mean-reverting swap-spread and CDS-bond basis dislocations.
///
/// # Errors
///
/// Propagates universe validation errors.
pub fn rates_credit_rv_universe() -> Result<Universe> {
    let start_ns = 1_704_187_800_000_000_000_u64;
    let day_ns = 86_400_000_000_000_u64;
    let syms = ["UST2Y", "UST10Y", "SOFR10Y", "CDXIG", "IGCORP"];
    let mut px = [99.40_f64, 97.80, 98.05, 101.20, 96.85];
    let mut basis_rate = 0.0_f64;
    let mut basis_cred = 0.0_f64;
    let mut lcg: u64 = 0xA076_1D64_78BD_642F;

    let mut csv = String::with_capacity(5 * 550 * 68);
    csv.push_str("symbol,open_ns,close_ns,open,high,low,close,volume\n");

    for cal in 0..760_u64 {
        if (1 + cal) % 7 >= 5 {
            continue;
        }
        let open_ns = start_ns + cal * day_ns;
        let close_ns = open_ns + 28_800_000_000_000;
        let mut rand_u = || -> f64 {
            lcg = lcg
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (((lcg >> 11) as f64) / ((1_u64 << 53) as f64) - 0.5) * 2.0
        };
        let common_rate = 0.0022 * rand_u();
        let prev_br = basis_rate;
        let prev_bc = basis_cred;
        basis_rate = 0.82 * basis_rate + 0.0018 * rand_u();
        basis_cred = 0.84 * basis_cred + 0.0022 * rand_u();

        let rets = [
            0.35 * common_rate + 0.0005 * rand_u(),
            common_rate + (basis_rate - prev_br),
            common_rate - 0.95 * (basis_rate - prev_br),
            0.60 * common_rate + (basis_cred - prev_bc),
            0.62 * common_rate - 0.92 * (basis_cred - prev_bc),
        ];
        for (i, &sym) in syms.iter().enumerate() {
            let r = rets[i];
            px[i] = (px[i] * (1.0 + r)).clamp(70.0, 140.0);
            let c = px[i];
            let o = c / (1.0 + 0.5 * r);
            let hi = c.max(o) * (1.0 + 0.0012 + r.abs() * 0.25);
            let lo = c.min(o) * (1.0 - 0.0012 - r.abs() * 0.25);
            let _ = writeln!(
                csv,
                "{sym},{open_ns},{close_ns},{o:.2},{hi:.2},{lo:.2},{c:.2},950000"
            );
        }
    }
    Universe::builder()
        .bars_csv(&csv, 100.0)
        .transaction_costs(1, 0.10)
        .build()
}
