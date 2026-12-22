//! Exchange trading calendars, statutory holiday engines, intraday auction/session phases,
//! Limit-Up/Limit-Down (`LULD`) price bands, Reg SHO Rule 201 Short-Sale Restriction (`SSR`)
//! circuit breakers, and listed derivatives expiration schedules (`U1`).
//!
//! Pure Rust and `wasm32-unknown-unknown` compatible with zero OS timezone database dependencies.

use serde::{Deserialize, Serialize};

use crate::economics::Side;
use crate::error::{Error, Result};
use crate::fixed::{Bps, PriceTicks};
use crate::time::UnixNanos;

const NANOS_PER_SEC: u64 = 1_000_000_000;
const SECS_PER_MIN: i64 = 60;
const SECS_PER_HOUR: i64 = 3_600;
const SECS_PER_DAY: i64 = 86_400;

/// Proleptic Gregorian calendar date `(year, month 1..=12, day 1..=31)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CivilDate {
    /// Four-digit calendar year (e.g., `2026`).
    pub year: i32,
    /// Month in `1..=12`.
    pub month: u8,
    /// Day of month in `1..=31`.
    pub day: u8,
}

impl CivilDate {
    /// Validates and constructs a [`CivilDate`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `month` or `day` is out of range for `year`.
    pub fn from_ymd(year: i32, month: u8, day: u8) -> Result<Self> {
        if !(1..=12).contains(&month) {
            return Err(Error::invalid(
                "civil_date.month",
                "month must lie in 1..=12",
            ));
        }
        let max_d = days_in_month(year, month);
        if day == 0 || day > max_d {
            return Err(Error::invalid("civil_date.day", "day exceeds month length"));
        }
        Ok(Self { year, month, day })
    }

    /// Converts days since `1970-01-01` (`UNIX` epoch) to [`CivilDate`] (Howard Hinnant $O(1)$ algorithm).
    #[must_use]
    pub const fn from_epoch_days(days_since_1970: i64) -> Self {
        let z = days_since_1970 + 719_468;
        let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
        let doe = (z - era * 146_097) as u64;
        let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
        let y = (yoe as i64) + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        let year = (y + if m <= 2 { 1 } else { 0 }) as i32;
        Self {
            year,
            month: m as u8,
            day: d as u8,
        }
    }

    /// Converts this [`CivilDate`] to days since `1970-01-01`.
    #[must_use]
    pub const fn to_epoch_days(self) -> i64 {
        let y = (self.year as i64) - if self.month <= 2 { 1 } else { 0 };
        let era = if y >= 0 { y } else { y - 399 } / 400;
        let yoe = (y - era * 400) as u64;
        let m = self.month as u64;
        let mp = if m > 2 { m - 3 } else { m + 9 };
        let doy = (153 * mp + 2) / 5 + (self.day as u64) - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + (doe as i64) - 719_468
    }

    /// ISO-like weekday index (`0 = Sunday`, `1 = Monday`, ..., `6 = Saturday`).
    #[must_use]
    pub const fn weekday_sun0(self) -> u8 {
        let d = self.to_epoch_days();
        // 1970-01-01 was Thursday (4)
        (d + 4).rem_euclid(7) as u8
    }

    /// Returns `true` on Saturday or Sunday.
    #[must_use]
    pub const fn is_weekend(self) -> bool {
        let w = self.weekday_sun0();
        w == 0 || w == 6
    }

    /// Midnight `00:00:00 UTC` of this date as [`UnixNanos`] (clamped to `0` prior to 1970).
    #[must_use]
    pub const fn midnight_utc_ns(self) -> UnixNanos {
        let secs = self.to_epoch_days() * SECS_PER_DAY;
        if secs <= 0 {
            UnixNanos(0)
        } else {
            UnixNanos((secs as u64).saturating_mul(NANOS_PER_SEC))
        }
    }
}

const fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

const fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

/// $k$-th occurrence (`k >= 1`) of `target_weekday` (`0 = Sun .. 6 = Sat`) in `(year, month)`.
#[must_use]
pub const fn nth_weekday_of_month(year: i32, month: u8, target_weekday: u8, nth: u8) -> CivilDate {
    let first = CivilDate {
        year,
        month,
        day: 1,
    };
    let w0 = first.weekday_sun0();
    let offset = (target_weekday + 7 - w0) % 7;
    let day = 1 + offset + 7 * (nth.saturating_sub(1));
    CivilDate { year, month, day }
}

const fn last_monday_of_may(year: i32) -> CivilDate {
    let may31 = CivilDate {
        year,
        month: 5,
        day: 31,
    };
    let w = may31.weekday_sun0();
    let back = (w + 7 - 1) % 7;
    CivilDate {
        year,
        month: 5,
        day: 31 - back,
    }
}

/// Anonymous Gregorian algorithm computing Easter Sunday and returning **Good Friday** (`Easter - 2d`).
#[must_use]
pub const fn good_friday(year: i32) -> CivilDate {
    let a = year % 19;
    let b = year / 100;
    let c = year % 100;
    let d = b / 4;
    let e = b % 4;
    let f = (b + 8) / 25;
    let g = (b - f + 1) / 3;
    let h = (19 * a + b - d - g + 15) % 30;
    let i = c / 4;
    let k = c % 4;
    let l = (32 + 2 * e + 2 * i - h - k) % 7;
    let m = (a + 11 * h + 22 * l) / 451;
    let month = ((h + l - 7 * m + 114) / 31) as u8;
    let day = (((h + l - 7 * m + 114) % 31) + 1) as u8;
    let easter = CivilDate { year, month, day };
    CivilDate::from_epoch_days(easter.to_epoch_days() - 2)
}

/// Standard 3rd-Friday monthly Equity/Index Options & quarterly `IMM` (`H/M/U/Z`) expiration date.
#[must_use]
pub const fn third_friday_of_month(year: i32, month: u8) -> CivilDate {
    nth_weekday_of_month(year, month, 5, 3)
}

const fn observed_us_fixed_holiday(year: i32, month: u8, day: u8) -> CivilDate {
    let raw = CivilDate { year, month, day };
    match raw.weekday_sun0() {
        6 => CivilDate::from_epoch_days(raw.to_epoch_days() - 1), // Saturday -> Friday
        0 => CivilDate::from_epoch_days(raw.to_epoch_days() + 1), // Sunday -> Monday
        _ => raw,
    }
}

const fn same_date(a: CivilDate, b: CivilDate) -> bool {
    a.year == b.year && a.month == b.month && a.day == b.day
}

/// Returns `true` when `date` is a full-day statutory **NYSE / NASDAQ** market holiday.
#[must_use]
pub const fn is_nyse_holiday(date: CivilDate) -> bool {
    if date.is_weekend() {
        return true;
    }
    let y = date.year;
    let new_year_this = observed_us_fixed_holiday(y, 1, 1);
    let new_year_next = observed_us_fixed_holiday(y + 1, 1, 1); // e.g., Dec 31 when Jan 1 is Sat
    let mlk = nth_weekday_of_month(y, 1, 1, 3);
    let presidents = nth_weekday_of_month(y, 2, 1, 3);
    let gf = good_friday(y);
    let memorial = last_monday_of_may(y);
    let juneteenth = if y >= 2022 {
        Some(observed_us_fixed_holiday(y, 6, 19))
    } else {
        None
    };
    let july4 = observed_us_fixed_holiday(y, 7, 4);
    let labor = nth_weekday_of_month(y, 9, 1, 1);
    let thanksgiving = nth_weekday_of_month(y, 11, 4, 4);
    let christmas = observed_us_fixed_holiday(y, 12, 25);

    same_date(date, new_year_this)
        || same_date(date, new_year_next)
        || same_date(date, mlk)
        || same_date(date, presidents)
        || same_date(date, gf)
        || same_date(date, memorial)
        || matches!(juneteenth, Some(j) if same_date(date, j))
        || same_date(date, july4)
        || same_date(date, labor)
        || same_date(date, thanksgiving)
        || same_date(date, christmas)
}

/// Returns `true` when `date` is a scheduled `13:00 ET` NYSE early-close session (Black Friday,
/// July 3rd weekday before Independence Day, and Dec 24th weekday before Christmas).
#[must_use]
pub const fn is_nyse_early_close(date: CivilDate) -> bool {
    if is_nyse_holiday(date) {
        return false;
    }
    let y = date.year;
    let thanksgiving = nth_weekday_of_month(y, 11, 4, 4);
    let black_friday = CivilDate::from_epoch_days(thanksgiving.to_epoch_days() + 1);
    if date.year == black_friday.year
        && date.month == black_friday.month
        && date.day == black_friday.day
    {
        return true;
    }
    if date.month == 7 && date.day == 3 && !date.is_weekend() {
        return true;
    }
    date.month == 12 && date.day == 24 && !date.is_weekend()
}

/// US Eastern Time (`America/New_York`) UTC offset in seconds (`-14_400` EDT / `-18_000` EST).
#[must_use]
pub const fn us_eastern_utc_offset_secs(ts: UnixNanos) -> i64 {
    let utc_secs = (ts.0 / NANOS_PER_SEC) as i64;
    let days = utc_secs.div_euclid(SECS_PER_DAY);
    let date = CivilDate::from_epoch_days(days);
    let dst_start = nth_weekday_of_month(date.year, 3, 0, 2); // 2nd Sunday in March @ 07:00 UTC
    let dst_end = nth_weekday_of_month(date.year, 11, 0, 1); // 1st Sunday in Nov @ 06:00 UTC
    let start_utc = dst_start.to_epoch_days() * SECS_PER_DAY + 7 * SECS_PER_HOUR;
    let end_utc = dst_end.to_epoch_days() * SECS_PER_DAY + 6 * SECS_PER_HOUR;
    if utc_secs >= start_utc && utc_secs < end_utc {
        -4 * SECS_PER_HOUR
    } else {
        -5 * SECS_PER_HOUR
    }
}

/// Trading session regime governing order acceptance, auction matching, and halts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum SessionPhase {
    /// Venue closed (weekends, overnight, or statutory holiday).
    Closed,
    /// Pre-market / order-collection session (`04:00–09:29:59 ET` on US equities).
    PreOpen,
    /// Walrasian Opening Call Auction uncrossing window.
    OpeningAuction,
    /// Regular continuous order-book trading (`Price-Time FIFO` / `Pro-Rata`).
    Continuous,
    /// Scheduled midday call auction (`EUREX` / `LSE`).
    IntradayAuction,
    /// Scheduled daily exchange maintenance break (`CME Globex 17:00–18:00 ET`).
    MaintenanceHalt,
    /// Regulatory volatility trading pause (`LULD` or market-wide circuit breaker).
    HaltedLuld,
    /// Walrasian Closing Call Auction uncrossing window.
    ClosingAuction,
    /// Extended after-hours continuous trading (`16:00–20:00 ET` on US equities).
    PostClose,
}

impl SessionPhase {
    /// Returns `true` when regular continuous lit/dark matching is active.
    #[must_use]
    pub const fn is_continuous(self) -> bool {
        matches!(self, Self::Continuous)
    }

    /// Returns `true` when orders may be queued or matched (including extended hours & auctions).
    #[must_use]
    pub const fn accepts_orders(self) -> bool {
        !matches!(
            self,
            Self::Closed | Self::MaintenanceHalt | Self::HaltedLuld
        )
    }
}

/// Built-in institutional exchange session calendars.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum ExchangeCalendar {
    /// US Cash Equities & Options (`NYSE` / `NASDAQ` / `CBOE` Eastern Time schedule + holidays).
    UsEquitiesNyse,
    /// `CME Globex` Futures & Options (`Sunday 18:00 ET – Friday 17:00 ET`, daily `17:00–18:00 ET` break).
    CmeGlobex,
    /// `EUREX / Xetra` European Equities & Derivatives (`09:00–17:30 CET` with `13:00` auction).
    EurexXetra,
    /// `London Stock Exchange` (`08:00–16:30 UK` with `12:00` intraday auction).
    LseEquities,
    /// OTC Institutional Spot/Forward FX (`Sunday 17:00 ET – Friday 17:00 ET`).
    Fx24x5,
    /// Centralized & On-Chain Crypto Spot, Perpetuals & DeFi AMMs (`24x7x365` continuous).
    Crypto24x7,
}

impl ExchangeCalendar {
    /// Evaluates the exact [`SessionPhase`] at UNIX timestamp `ts`.
    #[must_use]
    pub const fn session_phase_at(self, ts: UnixNanos) -> SessionPhase {
        match self {
            Self::Crypto24x7 => SessionPhase::Continuous,
            Self::UsEquitiesNyse => {
                let local_secs = ((ts.0 / NANOS_PER_SEC) as i64) + us_eastern_utc_offset_secs(ts);
                let local_days = local_secs.div_euclid(SECS_PER_DAY);
                let sod = local_secs.rem_euclid(SECS_PER_DAY);
                let date = CivilDate::from_epoch_days(local_days);
                if is_nyse_holiday(date) {
                    return SessionPhase::Closed;
                }
                let close_sod = if is_nyse_early_close(date) {
                    13 * SECS_PER_HOUR
                } else {
                    16 * SECS_PER_HOUR
                };
                let open_sod = 9 * SECS_PER_HOUR + 30 * SECS_PER_MIN;
                if sod < 4 * SECS_PER_HOUR {
                    SessionPhase::Closed
                } else if sod < open_sod - 60 {
                    SessionPhase::PreOpen
                } else if sod < open_sod {
                    SessionPhase::OpeningAuction
                } else if sod < close_sod - 60 {
                    SessionPhase::Continuous
                } else if sod < close_sod {
                    SessionPhase::ClosingAuction
                } else if !is_nyse_early_close(date) && sod < 20 * SECS_PER_HOUR {
                    SessionPhase::PostClose
                } else {
                    SessionPhase::Closed
                }
            }
            Self::CmeGlobex => {
                let local_secs = ((ts.0 / NANOS_PER_SEC) as i64) + us_eastern_utc_offset_secs(ts);
                let local_days = local_secs.div_euclid(SECS_PER_DAY);
                let sod = local_secs.rem_euclid(SECS_PER_DAY);
                let w = CivilDate::from_epoch_days(local_days).weekday_sun0();
                if w == 6 {
                    SessionPhase::Closed
                } else if w == 0 {
                    if sod >= 18 * SECS_PER_HOUR {
                        SessionPhase::Continuous
                    } else {
                        SessionPhase::Closed
                    }
                } else if w == 5 && sod >= 17 * SECS_PER_HOUR {
                    SessionPhase::Closed
                } else if sod >= 17 * SECS_PER_HOUR && sod < 18 * SECS_PER_HOUR {
                    SessionPhase::MaintenanceHalt
                } else {
                    SessionPhase::Continuous
                }
            }
            Self::Fx24x5 => {
                let local_secs = ((ts.0 / NANOS_PER_SEC) as i64) + us_eastern_utc_offset_secs(ts);
                let local_days = local_secs.div_euclid(SECS_PER_DAY);
                let sod = local_secs.rem_euclid(SECS_PER_DAY);
                let w = CivilDate::from_epoch_days(local_days).weekday_sun0();
                if w == 6
                    || (w == 0 && sod < 17 * SECS_PER_HOUR)
                    || (w == 5 && sod >= 17 * SECS_PER_HOUR)
                {
                    SessionPhase::Closed
                } else {
                    SessionPhase::Continuous
                }
            }
            Self::EurexXetra => {
                // CET = UTC+1 (simplified standard European session clock)
                let local_secs = ((ts.0 / NANOS_PER_SEC) as i64) + SECS_PER_HOUR;
                let local_days = local_secs.div_euclid(SECS_PER_DAY);
                let sod = local_secs.rem_euclid(SECS_PER_DAY);
                let d = CivilDate::from_epoch_days(local_days);
                let gf = good_friday(d.year);
                if d.is_weekend()
                    || (d.month == 1 && d.day == 1)
                    || (d.month == 12 && (d.day == 25 || d.day == 26))
                    || (d.month == gf.month && d.day == gf.day)
                {
                    return SessionPhase::Closed;
                }
                if sod < 8 * SECS_PER_HOUR + 50 * SECS_PER_MIN {
                    SessionPhase::Closed
                } else if sod < 9 * SECS_PER_HOUR {
                    SessionPhase::OpeningAuction
                } else if sod >= 13 * SECS_PER_HOUR && sod < 13 * SECS_PER_HOUR + 2 * SECS_PER_MIN {
                    SessionPhase::IntradayAuction
                } else if sod < 17 * SECS_PER_HOUR + 30 * SECS_PER_MIN {
                    SessionPhase::Continuous
                } else if sod < 17 * SECS_PER_HOUR + 35 * SECS_PER_MIN {
                    SessionPhase::ClosingAuction
                } else {
                    SessionPhase::Closed
                }
            }
            Self::LseEquities => {
                let utc_secs = (ts.0 / NANOS_PER_SEC) as i64;
                let days = utc_secs.div_euclid(SECS_PER_DAY);
                let sod = utc_secs.rem_euclid(SECS_PER_DAY);
                let d = CivilDate::from_epoch_days(days);
                if d.is_weekend()
                    || (d.month == 1 && d.day == 1)
                    || (d.month == 12 && (d.day == 25 || d.day == 26))
                {
                    return SessionPhase::Closed;
                }
                if sod < 7 * SECS_PER_HOUR + 50 * SECS_PER_MIN {
                    SessionPhase::Closed
                } else if sod < 8 * SECS_PER_HOUR {
                    SessionPhase::OpeningAuction
                } else if sod >= 12 * SECS_PER_HOUR && sod < 12 * SECS_PER_HOUR + 2 * SECS_PER_MIN {
                    SessionPhase::IntradayAuction
                } else if sod < 16 * SECS_PER_HOUR + 30 * SECS_PER_MIN {
                    SessionPhase::Continuous
                } else if sod < 16 * SECS_PER_HOUR + 35 * SECS_PER_MIN {
                    SessionPhase::ClosingAuction
                } else {
                    SessionPhase::Closed
                }
            }
        }
    }
}

/// SEC NMS Plan Limit-Up / Limit-Down (`LULD`) dynamic price-band monitor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct LuldPriceBands {
    reference_price: PriceTicks,
    band_width_bps: Bps,
    lower_band: PriceTicks,
    upper_band: PriceTicks,
    limit_state_entered_ns: Option<UnixNanos>,
    pause_threshold_ns: u64,
}

impl LuldPriceBands {
    /// Creates [`LuldPriceBands`] around `reference_price` (`band_width_bps = Bps::from_whole_bps(500)`
    /// for NMS Tier-1 `5%` stocks, `1000` for Tier-2 `10%` stocks).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `reference_price <= 0` or `band_width_bps <= 0`.
    pub fn new(
        reference_price: PriceTicks,
        band_width_bps: Bps,
        pause_threshold_ns: u64,
    ) -> Result<Self> {
        if reference_price.0 <= 0 || band_width_bps.0 <= 0 {
            return Err(Error::invalid(
                "luld.params",
                "reference_price and band_width_bps must be > 0",
            ));
        }
        let mut s = Self {
            reference_price,
            band_width_bps,
            lower_band: reference_price,
            upper_band: reference_price,
            limit_state_entered_ns: None,
            pause_threshold_ns,
        };
        s.recompute_bands();
        Ok(s)
    }

    fn recompute_bands(&mut self) {
        let frac = self.band_width_bps.as_fraction();
        let ref_f = self.reference_price.0 as f64;
        let delta = (ref_f * frac).round() as i64;
        self.lower_band = PriceTicks((self.reference_price.0 - delta).max(1));
        self.upper_band = PriceTicks(self.reference_price.0 + delta);
    }

    /// Inclusive `(lower_band, upper_band)` executable price corridor.
    #[must_use]
    pub const fn bands(&self) -> (PriceTicks, PriceTicks) {
        (self.lower_band, self.upper_band)
    }

    /// Updates the rolling 5-minute reference price when it moves by at least `1%` (`100 bps`).
    pub fn update_rolling_mean(&mut self, mean_trade_price: PriceTicks) {
        if mean_trade_price.0 <= 0 {
            return;
        }
        let diff = (mean_trade_price.0 - self.reference_price.0).abs() * 100;
        if diff >= self.reference_price.0 {
            self.reference_price = mean_trade_price;
            self.recompute_bands();
        }
    }

    /// Returns `true` when `limit_price` is legally executable inside LULD bands for `side`
    /// (Buys may not execute above `upper_band`; Sells may not execute below `lower_band`).
    #[must_use]
    pub const fn is_order_within_bands(&self, side: Side, limit_price: PriceTicks) -> bool {
        match side {
            Side::Buy => limit_price.0 <= self.upper_band.0,
            Side::Sell => limit_price.0 >= self.lower_band.0,
        }
    }

    /// Observes current BBO `(bid, ask)` at `now_ns`; returns `true` if a 15-second LULD
    /// **Trading Pause** (`SessionPhase::HaltedLuld`) has been triggered!
    pub fn on_bbo_tick(
        &mut self,
        best_bid: PriceTicks,
        best_ask: PriceTicks,
        now_ns: UnixNanos,
    ) -> bool {
        let at_limit = best_bid >= self.upper_band || best_ask <= self.lower_band;
        if at_limit {
            let start = *self.limit_state_entered_ns.get_or_insert(now_ns);
            now_ns.saturating_duration_since(start) >= self.pause_threshold_ns
        } else {
            self.limit_state_entered_ns = None;
            false
        }
    }
}

/// SEC Regulation SHO Rule 201 Short-Sale Restriction (`SSR` / Alternative Uptick Rule) tracker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct RegShoSsrState {
    prior_close: PriceTicks,
    trigger_price: PriceTicks,
    triggered: bool,
    active_until_ns: UnixNanos,
}

impl RegShoSsrState {
    /// Initializes a Rule 201 monitor from the prior regular-session close (`trigger = 90% * prior_close`).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `prior_close <= 0`.
    pub fn new(prior_close: PriceTicks) -> Result<Self> {
        if prior_close.0 <= 0 {
            return Err(Error::invalid("reg_sho.prior_close", "must be > 0"));
        }
        // -10% intraday drop threshold: floor(0.90 * prior_close)
        let trigger = PriceTicks((prior_close.0 * 9) / 10);
        Ok(Self {
            prior_close,
            trigger_price: trigger,
            triggered: false,
            active_until_ns: UnixNanos::ZERO,
        })
    }

    /// Returns `true` when Rule 201 SSR is currently active at `now_ns`.
    #[must_use]
    pub const fn is_active(&self, now_ns: UnixNanos) -> bool {
        self.triggered && now_ns.0 <= self.active_until_ns.0
    }

    /// Observes a regular-hours trade print at `trade_price`; trips SSR through `restriction_end_ns`
    /// when `trade_price <= 0.90 * prior_close`.
    pub fn on_trade_print(
        &mut self,
        trade_price: PriceTicks,
        now_ns: UnixNanos,
        restriction_end_ns: UnixNanos,
    ) -> bool {
        if !self.is_active(now_ns) && trade_price <= self.trigger_price {
            self.triggered = true;
            self.active_until_ns = restriction_end_ns;
        }
        self.is_active(now_ns)
    }

    /// Validates an outbound order under Reg SHO Rule 201: when SSR is active, any short-sale order
    /// must be priced strictly **at least 1 tick above** the current National Best Bid (`NBB`).
    #[must_use]
    pub const fn check_short_sale_price(
        &self,
        is_short_sale: bool,
        limit_price: PriceTicks,
        national_best_bid: PriceTicks,
        now_ns: UnixNanos,
    ) -> bool {
        if !is_short_sale || !self.is_active(now_ns) {
            return true;
        }
        limit_price.0 > national_best_bid.0
    }
}

#[cfg(test)]
mod tests {
    use crate::calendar::{
        CivilDate, ExchangeCalendar, LuldPriceBands, RegShoSsrState, SessionPhase, good_friday,
        is_nyse_early_close, is_nyse_holiday, third_friday_of_month,
    };
    use crate::economics::Side;
    use crate::error::Result;
    use crate::fixed::{Bps, PriceTicks};
    use crate::time::UnixNanos;

    #[test]
    fn civil_date_nyse_holidays_dst_and_session_phases_match_exchange_rules() -> Result<()> {
        // 2026 Good Friday is April 3, 2026; 2026 Independence Day (Sat Jul 4) observed Fri Jul 3!
        let gf_2026 = good_friday(2026);
        assert_eq!(gf_2026, CivilDate::from_ymd(2026, 4, 3)?);
        assert!(is_nyse_holiday(gf_2026));
        assert!(is_nyse_holiday(CivilDate::from_ymd(2026, 7, 3)?)); // Jul 4 2026 is Saturday!
        assert!(is_nyse_holiday(CivilDate::from_ymd(2026, 6, 19)?)); // Juneteenth

        // Black Friday 2026 (Nov 27, 2026) is an early-close day (13:00 ET)
        let bf_2026 = CivilDate::from_ymd(2026, 11, 27)?;
        assert!(is_nyse_early_close(bf_2026));

        // 2026-06-15 (Monday in EDT, UTC-4):
        // 13:29:30 UTC = 09:29:30 EDT -> OpeningAuction
        // 14:00:00 UTC = 10:00:00 EDT -> Continuous
        let mon = CivilDate::from_ymd(2026, 6, 15)?.midnight_utc_ns();
        let open_auc = mon.saturating_add_ns((13 * 3600 + 29 * 60 + 30) * 1_000_000_000);
        let cont = mon.saturating_add_ns(14 * 3600 * 1_000_000_000);
        assert_eq!(
            ExchangeCalendar::UsEquitiesNyse.session_phase_at(open_auc),
            SessionPhase::OpeningAuction
        );
        assert_eq!(
            ExchangeCalendar::UsEquitiesNyse.session_phase_at(cont),
            SessionPhase::Continuous
        );

        // CME Globex daily maintenance halt 17:00-18:00 EDT (21:30 UTC)
        let cme_halt = mon.saturating_add_ns((21 * 3600 + 30 * 60) * 1_000_000_000);
        assert_eq!(
            ExchangeCalendar::CmeGlobex.session_phase_at(cme_halt),
            SessionPhase::MaintenanceHalt
        );

        // Quarterly IMM / Monthly Options 3rd Friday of Dec 2026 -> Dec 18, 2026
        assert_eq!(
            third_friday_of_month(2026, 12),
            CivilDate::from_ymd(2026, 12, 18)?
        );
        Ok(())
    }

    #[test]
    fn luld_price_bands_and_reg_sho_ssr_circuit_breaker_enforce_compliance() -> Result<()> {
        // 5% Tier-1 LULD band around $100.00 (10_000 ticks) => [9_500, 10_500]
        let mut luld =
            LuldPriceBands::new(PriceTicks(10_000), Bps::from_whole_bps(500), 15_000_000_000)?;
        assert_eq!(luld.bands(), (PriceTicks(9_500), PriceTicks(10_500)));
        assert!(luld.is_order_within_bands(Side::Buy, PriceTicks(10_500)));
        assert!(!luld.is_order_within_bands(Side::Buy, PriceTicks(10_501)));
        assert!(!luld.on_bbo_tick(PriceTicks(10_500), PriceTicks(10_510), UnixNanos(1_000)));
        assert!(luld.on_bbo_tick(
            PriceTicks(10_500),
            PriceTicks(10_510),
            UnixNanos(16_000_000_000)
        ));

        // Reg SHO Rule 201 SSR: prior close 10_000 -> triggers at <= 9_000 (-10%)
        let mut ssr = RegShoSsrState::new(PriceTicks(10_000))?;
        assert!(!ssr.on_trade_print(PriceTicks(9_100), UnixNanos(10), UnixNanos(1_000)));
        assert!(ssr.on_trade_print(PriceTicks(9_000), UnixNanos(20), UnixNanos(1_000)));
        // Shorting AT NBB (8_995) is blocked; shorting 1 tick ABOVE NBB (8_996) is allowed!
        assert!(!ssr.check_short_sale_price(
            true,
            PriceTicks(8_995),
            PriceTicks(8_995),
            UnixNanos(30)
        ));
        assert!(ssr.check_short_sale_price(
            true,
            PriceTicks(8_996),
            PriceTicks(8_995),
            UnixNanos(30)
        ));
        Ok(())
    }
}
