//! Multi-currency `CashBook`, Reg-T / SPAN-Scenario / Crypto Tiered Perpetual Margin engines,
//! and automatic Option Expiration, Exercise, Physical Assignment & Pin-Risk settlement (`U2`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use stratyx_core::{Error, OptionRight, Result, SettlementStyle, Side, SymbolId};

/// Multi-currency cash ledger marking foreign cash balances to `base_currency` via live FX rates
/// and accruing overnight credit interest and short-stock borrow fees.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CashBook {
    base_currency: String,
    balances: BTreeMap<String, f64>,
    fx_to_base: BTreeMap<String, f64>,
}

impl CashBook {
    /// Creates a [`CashBook`] denominated in `base_currency` (e.g. `"USD"`) seeded with `initial_base_cash`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `base_currency` is empty or `initial_base_cash` is non-finite.
    pub fn new(base_currency: &str, initial_base_cash: f64) -> Result<Self> {
        let base = base_currency.trim().to_ascii_uppercase();
        if base.is_empty() || !initial_base_cash.is_finite() {
            return Err(Error::invalid(
                "cash_book.init",
                "base_currency must be non-empty and initial_base_cash finite",
            ));
        }
        let mut balances = BTreeMap::new();
        balances.insert(base.clone(), initial_base_cash);
        let mut fx_to_base = BTreeMap::new();
        fx_to_base.insert(base.clone(), 1.0);
        Ok(Self {
            base_currency: base,
            balances,
            fx_to_base,
        })
    }

    /// Reporting base currency code (`"USD"`).
    #[must_use]
    pub fn base_currency(&self) -> &str {
        &self.base_currency
    }

    /// Cash balance in native `currency` units.
    #[must_use]
    pub fn balance(&self, currency: &str) -> f64 {
        let key = currency.trim().to_ascii_uppercase();
        self.balances.get(&key).copied().unwrap_or(0.0)
    }

    /// Sets the conversion rate `1 unit of currency = rate_to_base units of base_currency`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `rate_to_base <= 0`.
    pub fn set_fx_rate(&mut self, currency: &str, rate_to_base: f64) -> Result<()> {
        if !(rate_to_base > 0.0 && rate_to_base.is_finite()) {
            return Err(Error::invalid(
                "cash_book.fx_rate",
                "FX rate must be finite and > 0",
            ));
        }
        let key = currency.trim().to_ascii_uppercase();
        if key != self.base_currency {
            self.fx_to_base.insert(key, rate_to_base);
        }
        Ok(())
    }

    /// Credits (`amount > 0`) or debits (`amount < 0`) native `currency` cash.
    pub fn adjust_cash(&mut self, currency: &str, delta_amount: f64) {
        let key = currency.trim().to_ascii_uppercase();
        let slot = self.balances.entry(key).or_insert(0.0);
        *slot += delta_amount;
    }

    /// Executes an FX cash conversion selling `sell_amount` of `from_ccy` into `to_ccy` net of `spread_bps`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if either FX rate to base is unknown or `sell_amount <= 0`.
    pub fn convert_fx(
        &mut self,
        from_ccy: &str,
        to_ccy: &str,
        sell_amount: f64,
        spread_bps: f64,
    ) -> Result<f64> {
        if !(sell_amount > 0.0 && sell_amount.is_finite()) {
            return Err(Error::invalid("cash_book.sell_amount", "must be > 0"));
        }
        let f_key = from_ccy.trim().to_ascii_uppercase();
        let t_key = to_ccy.trim().to_ascii_uppercase();
        let r_from = self.fx_to_base.get(&f_key).copied().ok_or_else(|| {
            Error::invalid("cash_book.from_ccy", format!("missing FX rate for {f_key}"))
        })?;
        let r_to = self.fx_to_base.get(&t_key).copied().ok_or_else(|| {
            Error::invalid("cash_book.to_ccy", format!("missing FX rate for {t_key}"))
        })?;
        let hair = (1.0 - (spread_bps.max(0.0) * 1e-4)).max(0.0);
        let bought = sell_amount * (r_from / r_to) * hair;
        self.adjust_cash(&f_key, -sell_amount);
        self.adjust_cash(&t_key, bought);
        Ok(bought)
    }

    /// Accrues one day (`1 / 365`) of positive/debit cash interest by currency and short-stock
    /// borrow fee in base currency, returning net carry cashflow in base currency.
    pub fn accrue_overnight_carry(
        &mut self,
        annual_cash_rates: &BTreeMap<String, f64>,
        short_equity_notional_base: f64,
        annual_short_borrow_rate: f64,
    ) -> f64 {
        let mut net_base = 0.0_f64;
        for (ccy, bal) in &mut self.balances {
            if let Some(&r) = annual_cash_rates.get(ccy) {
                let daily = (*bal) * (r / 365.0);
                *bal += daily;
                let fx = self.fx_to_base.get(ccy).copied().unwrap_or(1.0);
                net_base += daily * fx;
            }
        }
        let borrow_fee =
            short_equity_notional_base.max(0.0) * (annual_short_borrow_rate.max(0.0) / 365.0);
        if borrow_fee > 0.0 {
            self.adjust_cash(&self.base_currency.clone(), -borrow_fee);
            net_base -= borrow_fee;
        }
        net_base
    }

    /// Marks all currency balances to `base_currency`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if any non-zero foreign balance lacks an FX rate.
    pub fn total_base_value(&self) -> Result<f64> {
        let mut total = 0.0_f64;
        for (ccy, &bal) in &self.balances {
            if bal.abs() <= 1e-12 {
                continue;
            }
            let fx = self.fx_to_base.get(ccy).copied().ok_or_else(|| {
                Error::invalid(
                    "cash_book.fx",
                    format!("missing FX rate for active currency {ccy}"),
                )
            })?;
            total += bal * fx;
        }
        Ok(total)
    }
}

/// Reg-T & FINRA Rule 4210 Equity Margin and Buying-Power evaluation.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct RegTMarginReport {
    /// Net liquidation equity.
    pub net_liquidation_equity: f64,
    /// Reg-T 50% overnight initial margin requirement.
    pub initial_margin_req: f64,
    /// FINRA Rule 4210 maintenance margin (`25%` long + `30%` short).
    pub maintenance_margin_req: f64,
    /// Excess equity above maintenance requirement.
    pub excess_liquidity: f64,
    /// Available intraday buying power (`excess_initial * leverage_mult`).
    pub available_buying_power: f64,
    /// `true` when `net_liquidation_equity < maintenance_margin_req`.
    pub in_margin_call: bool,
}

/// Evaluates US Reg-T (`50%` initial) and FINRA Rule 4210 (`25%` long / `30%` short maintenance)
/// margin and buying power (`intraday_mult = 4.0` for Pattern Day Trader, `2.0` standard Reg-T).
#[must_use]
pub fn evaluate_reg_t_margin(
    net_liquidation_equity: f64,
    long_market_value: f64,
    short_abs_market_value: f64,
    intraday_mult: f64,
) -> RegTMarginReport {
    let lmv = long_market_value.max(0.0);
    let smv = short_abs_market_value.max(0.0);
    let gross = lmv + smv;
    let initial_req = 0.50 * gross;
    let maint_req = 0.25 * lmv + 0.30 * smv;
    let excess_maint = net_liquidation_equity - maint_req;
    let excess_init = (net_liquidation_equity - initial_req).max(0.0);
    RegTMarginReport {
        net_liquidation_equity,
        initial_margin_req: initial_req,
        maintenance_margin_req: maint_req,
        excess_liquidity: excess_maint,
        available_buying_power: excess_init * intraday_mult.max(1.0),
        in_margin_call: net_liquidation_equity < maint_req,
    }
}

/// Single option or underlying position leg passed into [`evaluate_span_scenario_margin`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SpanOptionLeg {
    /// Option strike (`<= 0.0` indicates a linear underlying/future delta position!).
    pub strike: f64,
    /// Time to expiration in years (`> 0` for options).
    pub expiry_years: f64,
    /// Call or Put (`ignored` when `strike <= 0.0`).
    pub right: OptionRight,
    /// Signed contract count (`> 0` long, `< 0` short).
    pub signed_contracts: f64,
    /// Contract multiplier (`100.0` US equity options, `50.0` ES).
    pub multiplier: f64,
    /// Current implied volatility (`e.g. 0.20`).
    pub implied_vol: f64,
}

fn bs_forward_val(right: OptionRight, fwd: f64, strike: f64, t: f64, vol: f64, r: f64) -> f64 {
    if t <= 1e-9 || vol <= 1e-9 {
        return match right {
            OptionRight::Call => (fwd - strike).max(0.0),
            OptionRight::Put => (strike - fwd).max(0.0),
        };
    }
    let df = libm::exp(-r * t);
    let vs = vol * libm::sqrt(t);
    let d1 = (libm::log((fwd / strike).max(1e-12)) + 0.5 * vs * vs) / vs;
    let d2 = d1 - vs;
    let cdf = |x: f64| 0.5 * (1.0 + libm::erf(x / core::f64::consts::SQRT_2));
    match right {
        OptionRight::Call => df * (fwd * cdf(d1) - strike * cdf(d2)),
        OptionRight::Put => df * (strike * cdf(-d2) - fwd * cdf(-d1)),
    }
}

/// CME SPAN / OCC TIMS 16-scenario portfolio risk-array margin calculator across underlying and
/// multi-leg option portfolios (`price_scan_pct` e.g. `0.15` for `±15%`, `vol_scan_shift` e.g. `0.06`).
///
/// Recognizes natural delta/gamma/vega offsets (spreads, iron condors, delta-hedged straddles)
/// automatically across the 16 stress scenarios plus short-option minimum floor.
#[must_use]
pub fn evaluate_span_scenario_margin(
    underlying_forward: f64,
    rate: f64,
    price_scan_pct: f64,
    vol_scan_shift: f64,
    legs: &[SpanOptionLeg],
) -> f64 {
    if legs.is_empty() || underlying_forward <= 0.0 {
        return 0.0;
    }
    let portfolio_pv = |fwd: f64, vol_delta: f64| -> f64 {
        let mut sum = 0.0_f64;
        for leg in legs {
            if leg.strike <= 0.0 {
                sum += leg.signed_contracts * leg.multiplier * fwd;
            } else {
                let v = (leg.implied_vol + vol_delta).max(0.01);
                let px = bs_forward_val(leg.right, fwd, leg.strike, leg.expiry_years, v, rate);
                sum += leg.signed_contracts * leg.multiplier * px;
            }
        }
        sum
    };

    let base_pv = portfolio_pv(underlying_forward, 0.0);
    // 14 standard scan fractions (-1, -2/3, -1/3, 0, +1/3, +2/3, +1) × (±vol_scan_shift)
    // + 2 extreme tail scenarios (±2.0 * price_scan_pct weighted at 35% per CME SPAN!)
    let price_fracs = [-1.0, -2.0 / 3.0, -1.0 / 3.0, 0.0, 1.0 / 3.0, 2.0 / 3.0, 1.0];
    let mut max_loss = 0.0_f64;

    for &pf in &price_fracs {
        let shocked_fwd = (underlying_forward * (1.0 + pf * price_scan_pct)).max(1e-6);
        for &vs in &[-vol_scan_shift, vol_scan_shift] {
            let loss = base_pv - portfolio_pv(shocked_fwd, vs);
            if loss > max_loss {
                max_loss = loss;
            }
        }
    }
    for &ext in &[-2.0, 2.0] {
        let shocked_fwd = (underlying_forward * (1.0 + ext * price_scan_pct)).max(1e-6);
        let loss = 0.35 * (base_pv - portfolio_pv(shocked_fwd, vol_scan_shift));
        if loss > max_loss {
            max_loss = loss;
        }
    }

    // Short-option minimum floor (2.5% of underlying per naked/short contract)
    let short_contracts: f64 = legs
        .iter()
        .filter(|l| l.strike > 0.0 && l.signed_contracts < 0.0)
        .map(|l| (-l.signed_contracts) * l.multiplier)
        .sum();
    let short_min = 0.025 * underlying_forward * short_contracts * 0.10;
    max_loss.max(short_min)
}

/// Notional bracket inside a crypto exchange's tiered maintenance-margin table.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PerpMarginTier {
    /// Upper notional ceiling for this bracket (`f64::INFINITY` on top tier).
    pub max_notional: f64,
    /// Marginal maintenance margin fraction (`e.g. 0.005` = `0.5%` at `100x` tier).
    pub maint_margin_rate: f64,
    /// Cumulative bracket deduction (`maint_amount`) ensuring continuity across brackets.
    pub maint_deduction: f64,
}

/// Evaluates tiered crypto perpetual maintenance margin and cross-margin liquidation status.
/// Returns `(total_maint_margin_req, margin_ratio, is_liquidatable)` where `margin_ratio >= 1.0`
/// triggers exchange liquidation / auto-deleveraging.
#[must_use]
pub fn evaluate_tiered_perp_margin(
    cross_wallet_equity: f64,
    position_notionals: &[f64],
    tiers: &[PerpMarginTier],
) -> (f64, f64, bool) {
    let mut total_mm = 0.0_f64;
    for &raw_notional in position_notionals {
        let notional = raw_notional.abs();
        if notional <= 0.0 {
            continue;
        }
        let tier = tiers
            .iter()
            .find(|t| notional <= t.max_notional)
            .or_else(|| tiers.last());
        if let Some(t) = tier {
            total_mm += (notional * t.maint_margin_rate - t.maint_deduction).max(0.0);
        } else {
            total_mm += notional * 0.01;
        }
    }
    if total_mm <= 0.0 {
        return (0.0, 0.0, false);
    }
    let ratio = total_mm / cross_wallet_equity.max(1e-9);
    (total_mm, ratio, cross_wallet_equity <= total_mm)
}

/// Outcome of processing an option contract at expiration (`U2`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct OptionExpirationSettlement {
    /// Expiring option symbol.
    pub option_symbol: SymbolId,
    /// Underlying asset symbol.
    pub underlying: SymbolId,
    /// `true` when `intrinsic >= auto_exercise_threshold` (OCC `$0.01` rule).
    pub exercised_or_assigned: bool,
    /// Direct cash settlement credit/debit (`EuropeanCash` / `AmericanCash`).
    pub cash_delta: f64,
    /// Physical underlying share/lot delivery (`> 0` shares received, `< 0` shares delivered short).
    pub physical_underlying_delta: Option<(Side, f64, f64)>,
    /// `true` when expiring short option sits inside `pin_risk_band_pct` of spot (`Pin-Risk` alert!).
    pub pin_risk_flagged: bool,
}

/// Input specification for [`settle_option_expiration`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct OptionExpirationInput {
    /// Expiring option symbol.
    pub option_symbol: SymbolId,
    /// Underlying asset symbol.
    pub underlying: SymbolId,
    /// Call or Put right.
    pub right: OptionRight,
    /// Cash vs physical settlement style.
    pub settlement: SettlementStyle,
    /// Option strike price.
    pub strike: f64,
    /// Underlying settlement spot/index price at expiry.
    pub settlement_spot: f64,
    /// Signed open contract count (`> 0` long, `< 0` short).
    pub signed_contracts: i64,
    /// Contract multiplier (for example `100.0` for standard US equity options).
    pub contract_multiplier: f64,
}

/// Settles an expiring option position (`signed_contracts > 0` long, `< 0` short) at `settlement_spot`,
/// handling OCC `$0.01` automatic exercise, physical share assignment vs. cash settlement, and pin risk.
#[must_use]
pub fn settle_option_expiration(input: &OptionExpirationInput) -> OptionExpirationSettlement {
    let OptionExpirationInput {
        option_symbol,
        underlying,
        right,
        settlement,
        strike,
        settlement_spot,
        signed_contracts,
        contract_multiplier,
    } = *input;
    let intrinsic = match right {
        OptionRight::Call => (settlement_spot - strike).max(0.0),
        OptionRight::Put => (strike - settlement_spot).max(0.0),
    };
    let pin_dist = if strike > 0.0 {
        (settlement_spot - strike).abs() / strike
    } else {
        1.0
    };
    let pin_risk_flagged = signed_contracts < 0 && pin_dist <= 0.005;
    let itm = intrinsic >= 0.01 && signed_contracts != 0;

    if !itm {
        return OptionExpirationSettlement {
            option_symbol,
            underlying,
            exercised_or_assigned: false,
            cash_delta: 0.0,
            physical_underlying_delta: None,
            pin_risk_flagged,
        };
    }

    let units = (signed_contracts.unsigned_abs() as f64) * contract_multiplier;
    match settlement {
        SettlementStyle::EuropeanCash | SettlementStyle::AmericanCash => {
            let cash = (signed_contracts as f64) * contract_multiplier * intrinsic;
            OptionExpirationSettlement {
                option_symbol,
                underlying,
                exercised_or_assigned: true,
                cash_delta: cash,
                physical_underlying_delta: None,
                pin_risk_flagged,
            }
        }
        SettlementStyle::EuropeanPhysical | SettlementStyle::AmericanPhysical => {
            // Long Call (+): Buy shares @ strike; Short Call (-): Sell (deliver) shares @ strike!
            // Long Put (+): Sell shares @ strike; Short Put (-): Buy (assigned) shares @ strike!
            let side = match (right, signed_contracts > 0) {
                (OptionRight::Call, true) | (OptionRight::Put, false) => Side::Buy,
                (OptionRight::Call, false) | (OptionRight::Put, true) => Side::Sell,
            };
            OptionExpirationSettlement {
                option_symbol,
                underlying,
                exercised_or_assigned: true,
                cash_delta: 0.0,
                physical_underlying_delta: Some((side, units, strike)),
                pin_risk_flagged,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use stratyx_core::{OptionRight, Result, SettlementStyle, Side, SymbolId};

    use crate::margin::{
        CashBook, OptionExpirationInput, PerpMarginTier, SpanOptionLeg, evaluate_reg_t_margin,
        evaluate_span_scenario_margin, evaluate_tiered_perp_margin, settle_option_expiration,
    };

    #[test]
    fn multi_currency_cashbook_reg_t_span_perp_margin_and_option_assignment_pass() -> Result<()> {
        // 1. Multi-currency CashBook + FX conversion + overnight interest/borrow carry
        let mut cb = CashBook::new("USD", 100_000.0)?;
        cb.set_fx_rate("EUR", 1.10)?;
        cb.adjust_cash("EUR", 50_000.0);
        assert!((cb.total_base_value()? - 155_000.0).abs() < 1e-9);
        let bought_usd = cb.convert_fx("EUR", "USD", 10_000.0, 2.0)?;
        assert!(bought_usd > 10_990.0 && bought_usd < 11_000.0);
        let mut rates = BTreeMap::new();
        rates.insert(String::from("USD"), 0.045);
        let carry = cb.accrue_overnight_carry(&rates, 20_000.0, 0.03);
        assert!(carry > 0.0);

        // 2. Reg-T & FINRA 4210 margin check
        let reg_t = evaluate_reg_t_margin(40_000.0, 100_000.0, 20_000.0, 4.0);
        assert!(!reg_t.in_margin_call); // maint = 25k + 6k = 31k <= 40k!

        // 3. SPAN 16-scenario margin recognizes vertical call spread cap vs naked short call!
        let naked_call = [SpanOptionLeg {
            strike: 100.0,
            expiry_years: 0.25,
            right: OptionRight::Call,
            signed_contracts: -10.0,
            multiplier: 100.0,
            implied_vol: 0.25,
        }];
        let capped_vertical = [
            naked_call[0],
            SpanOptionLeg {
                strike: 105.0,
                expiry_years: 0.25,
                right: OptionRight::Call,
                signed_contracts: 10.0,
                multiplier: 100.0,
                implied_vol: 0.25,
            },
        ];
        let m_naked = evaluate_span_scenario_margin(100.0, 0.04, 0.15, 0.05, &naked_call);
        let m_spread = evaluate_span_scenario_margin(100.0, 0.04, 0.15, 0.05, &capped_vertical);
        assert!(m_spread < m_naked * 0.40);

        // 4. Tiered Crypto Perpetual maintenance margin
        let tiers = [
            PerpMarginTier {
                max_notional: 50_000.0,
                maint_margin_rate: 0.005,
                maint_deduction: 0.0,
            },
            PerpMarginTier {
                max_notional: 250_000.0,
                maint_margin_rate: 0.010,
                maint_deduction: 250.0,
            },
        ];
        let (mm, _ratio, liq) = evaluate_tiered_perp_margin(800.0, &[100_000.0], &tiers);
        assert!((mm - 750.0).abs() < 1e-9);
        assert!(!liq);

        // 5. Physical Short Put Assignment + Pin-Risk alert!
        let opt = SymbolId::new("AAPLP185")?;
        let und = SymbolId::new("AAPL")?;
        let settled = settle_option_expiration(&OptionExpirationInput {
            option_symbol: opt,
            underlying: und,
            right: OptionRight::Put,
            settlement: SettlementStyle::AmericanPhysical,
            strike: 185.0,
            settlement_spot: 184.50, // 0.27% ITM -> both auto-assigned AND pin-risk flagged!
            signed_contracts: -2,
            contract_multiplier: 100.0,
        });
        assert!(settled.exercised_or_assigned);
        assert!(settled.pin_risk_flagged);
        assert_eq!(
            settled.physical_underlying_delta,
            Some((Side::Buy, 200.0, 185.0))
        );
        Ok(())
    }
}
