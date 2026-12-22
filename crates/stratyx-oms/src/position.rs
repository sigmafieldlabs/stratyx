//! Worst-case pending + filled position exposure, FIFO/LIFO/Average-Cost multi-asset ledger,
//! perpetual funding & liquidation math, and aggregated Option Greeks (`OM02`).

use std::collections::{BTreeMap, VecDeque};

use serde::{Deserialize, Serialize};
use stratyx_core::{Error, LotQty, Result, Side, SymbolId, UnixNanos};

/// Aggregated derivative sensitivities for an options or multi-asset trading book.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PortfolioGreeks {
    /// Net underlying-equivalent delta.
    pub delta: f64,
    /// Net second-order spot convexity gamma.
    pub gamma: f64,
    /// Net volatility sensitivity per `1%` (`0.01`) implied-vol move.
    pub vega: f64,
    /// Net daily time decay theta.
    pub theta: f64,
}

impl PortfolioGreeks {
    /// Adds `rhs` scaled by `scale` into `self`.
    #[must_use]
    pub fn add_scaled(self, rhs: Self, scale: f64) -> Self {
        Self {
            delta: self.delta + rhs.delta * scale,
            gamma: self.gamma + rhs.gamma * scale,
            vega: self.vega + rhs.vega * scale,
            theta: self.theta + rhs.theta * scale,
        }
    }
}

/// Real-time per-symbol position and worst-case pending open-order tracker.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PositionTracker {
    /// Signed settled/filled position in lots (`> 0` long, `< 0` short).
    pub net_qty: LotQty,
    /// Sum of remaining unfilled buy orders currently working or in flight (`>= 0`).
    pub open_buy_qty: LotQty,
    /// Sum of remaining unfilled sell orders currently working or in flight (`>= 0`).
    pub open_sell_qty: LotQty,
    /// Cumulative realized perpetual funding or borrow cashflow in quote currency.
    pub cumulative_carry_cash: f64,
    /// Live option/derivative Greeks attributed to this instrument or desk.
    pub greeks: PortfolioGreeks,
}

impl PositionTracker {
    /// Worst-case long position if every working buy order fills while zero sell orders fill.
    #[must_use]
    pub const fn worst_case_long(&self) -> LotQty {
        LotQty(self.net_qty.0.saturating_add(self.open_buy_qty.0))
    }

    /// Worst-case short position (`<= 0`) if every working sell order fills while zero buys fill.
    #[must_use]
    pub const fn worst_case_short(&self) -> LotQty {
        LotQty(self.net_qty.0.saturating_sub(self.open_sell_qty.0))
    }

    /// Worst-case absolute exposure after admitting a candidate `(side, qty)` order.
    #[must_use]
    pub const fn projected_abs_exposure(&self, side: Side, candidate_qty: LotQty) -> i64 {
        match side {
            Side::Buy => self
                .worst_case_long()
                .0
                .saturating_add(candidate_qty.0)
                .saturating_abs(),
            Side::Sell => self
                .worst_case_short()
                .0
                .saturating_sub(candidate_qty.0)
                .saturating_abs(),
        }
    }
}

/// Tax-lot and cost-basis matching convention for [`AccountLedger`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum LotAccountingMethod {
    /// First-In, First-Out lot closure.
    #[default]
    Fifo,
    /// Last-In, First-Out lot closure.
    Lifo,
    /// Pooled weighted-average cost basis.
    AverageCost,
}

/// Individual open position lot tracked inside [`AccountLedger`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct OpenLot {
    /// Signed open quantity (`> 0` long, `< 0` short).
    pub signed_qty: f64,
    /// Entry execution price per unit (excluding explicit fees).
    pub entry_price: f64,
    /// Timestamp when the lot was opened.
    pub opened_ns: UnixNanos,
}

/// Exact multi-asset portfolio accounting ledger enforcing conservation across cash, realized PnL,
/// unrealized MTM, fees/rebates, and perpetual funding / short-borrow carry (`OM02`).
#[derive(Debug, Clone)]
pub struct AccountLedger {
    lot_method: LotAccountingMethod,
    initial_cash: f64,
    cash_balance: f64,
    realized_trading_pnl: f64,
    cumulative_net_fees: f64,
    cumulative_funding_cash: f64,
    lots: BTreeMap<SymbolId, VecDeque<OpenLot>>,
    multipliers: BTreeMap<SymbolId, f64>,
    greeks_by_symbol: BTreeMap<SymbolId, PortfolioGreeks>,
}

impl AccountLedger {
    /// Initializes an [`AccountLedger`] funded with `initial_cash`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `initial_cash` is non-finite.
    pub fn new(initial_cash: f64, lot_method: LotAccountingMethod) -> Result<Self> {
        if !initial_cash.is_finite() {
            return Err(Error::invalid("ledger.initial_cash", "must be finite"));
        }
        Ok(Self {
            lot_method,
            initial_cash,
            cash_balance: initial_cash,
            realized_trading_pnl: 0.0,
            cumulative_net_fees: 0.0,
            cumulative_funding_cash: 0.0,
            lots: BTreeMap::new(),
            multipliers: BTreeMap::new(),
            greeks_by_symbol: BTreeMap::new(),
        })
    }

    /// Registers a contract value multiplier for `symbol` (defaults to `1.0` for spot/equities).
    pub fn set_contract_multiplier(&mut self, symbol: SymbolId, multiplier: f64) {
        if multiplier > 0.0 && multiplier.is_finite() {
            self.multipliers.insert(symbol, multiplier);
        }
    }

    fn multiplier(&self, symbol: SymbolId) -> f64 {
        self.multipliers.get(&symbol).copied().unwrap_or(1.0)
    }

    /// Initial account funding cash balance.
    #[must_use]
    pub const fn initial_cash(&self) -> f64 {
        self.initial_cash
    }

    /// Current settled cash balance in reporting currency.
    #[must_use]
    pub const fn cash_balance(&self) -> f64 {
        self.cash_balance
    }

    /// Cumulative realized trading PnL (gross of explicit fees and carry).
    #[must_use]
    pub const fn realized_trading_pnl(&self) -> f64 {
        self.realized_trading_pnl
    }

    /// Cumulative explicit fees paid minus maker/inverted rebates earned.
    #[must_use]
    pub const fn cumulative_net_fees(&self) -> f64 {
        self.cumulative_net_fees
    }

    /// Cumulative perpetual funding + short-borrow cashflows (`> 0` net received, `< 0` net paid).
    #[must_use]
    pub const fn cumulative_funding_cash(&self) -> f64 {
        self.cumulative_funding_cash
    }

    /// Net signed open quantity for `symbol`.
    #[must_use]
    pub fn net_position(&self, symbol: SymbolId) -> f64 {
        self.lots
            .get(&symbol)
            .map_or(0.0, |q| q.iter().map(|l| l.signed_qty).sum())
    }

    /// Updates unit Greeks for `symbol` and returns total portfolio-wide aggregated [`PortfolioGreeks`].
    pub fn update_unit_greeks(
        &mut self,
        symbol: SymbolId,
        unit_greeks: PortfolioGreeks,
    ) -> PortfolioGreeks {
        self.greeks_by_symbol.insert(symbol, unit_greeks);
        self.total_portfolio_greeks()
    }

    /// Sums position-weighted [`PortfolioGreeks`] across all open instruments.
    #[must_use]
    pub fn total_portfolio_greeks(&self) -> PortfolioGreeks {
        let mut total = PortfolioGreeks::default();
        for (&sym, &ug) in &self.greeks_by_symbol {
            let pos = self.net_position(sym) * self.multiplier(sym);
            if pos.abs() > 1e-12 {
                total = total.add_scaled(ug, pos);
            }
        }
        total
    }

    /// Books an execution fill `(symbol, side, qty, fill_price, fee_cash, ts_ns)` under the
    /// configured [`LotAccountingMethod`] (`FIFO`, `LIFO`, or `AverageCost`).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `qty <= 0` or `fill_price <= 0`.
    pub fn record_fill(
        &mut self,
        symbol: SymbolId,
        side: Side,
        qty: f64,
        fill_price: f64,
        fee_cash: f64,
        ts_ns: UnixNanos,
    ) -> Result<f64> {
        if !(qty > 0.0 && qty.is_finite() && fill_price > 0.0 && fill_price.is_finite()) {
            return Err(Error::invalid(
                "ledger.fill",
                "qty and fill_price must be finite and > 0",
            ));
        }
        let mult = self.multiplier(symbol);
        let signed_trade = (side.sign() as f64) * qty;

        // Cash settlement: buying reduces cash by `qty * price * mult`; selling increases cash.
        self.cash_balance -= signed_trade * fill_price * mult + fee_cash;
        self.cumulative_net_fees += fee_cash;

        let queue = self.lots.entry(symbol).or_default();
        let mut rem = signed_trade;
        let mut step_realized = 0.0_f64;

        if self.lot_method == LotAccountingMethod::AverageCost && !queue.is_empty() {
            // Collapse existing same-sign lots into a single pooled average-cost lot first
            let total_q: f64 = queue.iter().map(|l| l.signed_qty).sum();
            if total_q.abs() > 1e-12 {
                let weighted_px = queue
                    .iter()
                    .map(|l| l.signed_qty.abs() * l.entry_price)
                    .sum::<f64>()
                    / total_q.abs();
                let first_ts = queue.front().map_or(ts_ns, |l| l.opened_ns);
                queue.clear();
                queue.push_back(OpenLot {
                    signed_qty: total_q,
                    entry_price: weighted_px,
                    opened_ns: first_ts,
                });
            } else {
                queue.clear();
            }
        }

        while rem.abs() > 1e-12 {
            let closes_existing = queue
                .front()
                .is_some_and(|head| head.signed_qty * rem < 0.0);
            if !closes_existing {
                queue.push_back(OpenLot {
                    signed_qty: rem,
                    entry_price: fill_price,
                    opened_ns: ts_ns,
                });
                break;
            }

            let lot_opt = match self.lot_method {
                LotAccountingMethod::Fifo | LotAccountingMethod::AverageCost => queue.pop_front(),
                LotAccountingMethod::Lifo => queue.pop_back(),
            };
            let Some(mut open_lot) = lot_opt else {
                break;
            };

            let closed_mag = open_lot.signed_qty.abs().min(rem.abs());
            let dir = if open_lot.signed_qty > 0.0 { 1.0 } else { -1.0 };
            step_realized += dir * closed_mag * (fill_price - open_lot.entry_price) * mult;

            open_lot.signed_qty -= dir * closed_mag;
            rem += dir * closed_mag;

            if open_lot.signed_qty.abs() > 1e-12 {
                match self.lot_method {
                    LotAccountingMethod::Fifo | LotAccountingMethod::AverageCost => {
                        queue.push_front(open_lot);
                    }
                    LotAccountingMethod::Lifo => queue.push_back(open_lot),
                }
            }
        }

        self.realized_trading_pnl += step_realized;
        Ok(step_realized)
    }

    /// Settles periodic linear or inverse crypto perpetual funding:
    /// - Linear (`is_inverse = false`): `cashflow = -net_pos * mult * mark_price * funding_rate`
    ///   (positive funding rate means longs pay shorts!).
    /// - Inverse (`is_inverse = true`): `cashflow = -net_pos * mult / mark_price * funding_rate`.
    pub fn apply_perpetual_funding(
        &mut self,
        symbol: SymbolId,
        mark_price: f64,
        funding_rate: f64,
        is_inverse: bool,
    ) -> f64 {
        if mark_price <= 0.0 || !funding_rate.is_finite() {
            return 0.0;
        }
        let pos = self.net_position(symbol);
        if pos.abs() <= 1e-12 {
            return 0.0;
        }
        let mult = self.multiplier(symbol);
        let notional = if is_inverse {
            (pos * mult) / mark_price
        } else {
            pos * mult * mark_price
        };
        let cashflow = -notional * funding_rate;
        self.cash_balance += cashflow;
        self.cumulative_funding_cash += cashflow;
        cashflow
    }

    /// Computes total unrealized mark-to-market PnL across open lots given `mark_prices`.
    #[must_use]
    pub fn unrealized_pnl(&self, mark_prices: &BTreeMap<SymbolId, f64>) -> f64 {
        let mut total = 0.0_f64;
        for (&sym, queue) in &self.lots {
            if let Some(&mark) = mark_prices.get(&sym) {
                let mult = self.multiplier(sym);
                for lot in queue {
                    total += lot.signed_qty * (mark - lot.entry_price) * mult;
                }
            }
        }
        total
    }

    /// Total account liquidation equity (`cash_balance + open_position_market_value`), which equals
    /// `initial_cash + realized_trading_pnl + unrealized_pnl + cumulative_funding_cash - cumulative_net_fees`.
    #[must_use]
    pub fn total_equity(&self, mark_prices: &BTreeMap<SymbolId, f64>) -> f64 {
        let mut market_val = 0.0_f64;
        for (&sym, queue) in &self.lots {
            let mult = self.multiplier(sym);
            for lot in queue {
                let mark = mark_prices.get(&sym).copied().unwrap_or(lot.entry_price);
                market_val += lot.signed_qty * mark * mult;
            }
        }
        self.cash_balance + market_val
    }
}

/// Solves isolated-margin perpetual liquidation price given `entry_price > 0`, `leverage >= 1`, and
/// `maintenance_margin_frac` (`0 < mm < 1 / leverage`):
/// - Linear Long: $P_{\text{liq}} = P_0 \frac{1 - 1/L}{1 - m}$
/// - Linear Short: $P_{\text{liq}} = P_0 \frac{1 + 1/L}{1 + m}$
#[must_use]
pub fn isolated_perp_liquidation_price(
    side: Side,
    entry_price: f64,
    leverage: f64,
    maintenance_margin_frac: f64,
) -> f64 {
    if entry_price <= 0.0 || leverage < 1.0 || maintenance_margin_frac < 0.0 {
        return 0.0;
    }
    let inv_lev = 1.0 / leverage;
    match side {
        Side::Buy => {
            let denom = (1.0 - maintenance_margin_frac).max(1e-9);
            (entry_price * (1.0 - inv_lev) / denom).max(0.0)
        }
        Side::Sell => entry_price * (1.0 + inv_lev) / (1.0 + maintenance_margin_frac),
    }
}
