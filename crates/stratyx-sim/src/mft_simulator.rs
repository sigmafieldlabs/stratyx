//! Multi-Asset Intraday Event-Driven Simulator (`MFT`, `Phase 1B`) bridging single-book nanosecond
//! L3 replay (`HFT`) and close-only matrix vectorization (`LFT`).
//!
//! Replays k-way timestamp-ordered multi-symbol bars across all 9 Stratyx bar clocks, look-ahead-safe
//! Point-in-Time (`known_at_ns`) fundamental disclosures, option chains, and funding/carry intervals;
//! simulates realistic intrabar `Market`, `Limit`, `Stop` / `TrailingStop`, and `Bracket` (`OCO`)
//! executions with half-spread + square-root market impact; and tracks multi-asset margin
//! utilization (`Reg-T`, `SPAN`, `Perpetual`) and portfolio Greeks / `DV01` / `CS01`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use stratyx_analytics::PortfolioRiskMetrics;
use stratyx_book::TimeInForce;
use stratyx_core::{
    Bps, ClientOrderId, Error, FeeSchedule, InstrumentSpec, LiquidityRole, LotQty, PriceTicks,
    Result, Side, SymbolId, TickScale, UnixNanos,
};
use stratyx_data::{Bar, FundamentalPoint, OptionChainSnapshot};
use stratyx_oms::OrderType;
use stratyx_strategy::{
    AnalyticalMultiAssetValuator, MultiAssetValuationSource, OrderCommand, Strategy,
    StrategyContext,
};

/// Configuration for [`MultiAssetEventSimulator`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct MftSimulationConfig {
    /// Initial reporting-currency cash balance (`> 0`).
    pub initial_cash: f64,
    /// Annualization factor for return/Sharpe diagnostics (e.g. `252.0` daily, `252.0 * 78.0` 5-min).
    pub periods_per_year: f64,
    /// Venue maker/taker explicit fee and rebate schedule.
    pub fees: FeeSchedule,
    /// Half-spread crossing cost in tenths-of-bps for aggressive market/stop fills.
    pub half_spread_bps: Bps,
    /// Square-root temporary market impact coefficient $\eta \ge 0$ (`impact = eta * vol * sqrt(q / V)`).
    pub sqrt_impact_eta: f64,
    /// Annualized short-borrow / financing rate in tenths-of-bps applied to short cash/equity notional.
    pub short_borrow_annual_bps: Bps,
    /// Periodic perpetual funding rate in tenths-of-bps applied per bar to `CryptoPerpetual` positions.
    pub perp_funding_per_bar_bps: Bps,
    /// Initial margin requirement fraction (`0.50` Reg-T, `0.08` Futures SPAN, `0.05` Perp).
    pub default_initial_margin_ratio: f64,
}

impl Default for MftSimulationConfig {
    fn default() -> Self {
        Self {
            initial_cash: 1_000_000.0,
            periods_per_year: 252.0,
            fees: FeeSchedule {
                maker_bps: Bps(-5),
                taker_bps: Bps(15),
            },
            half_spread_bps: Bps(20), // 2.0 bps
            sqrt_impact_eta: 0.12,
            short_borrow_annual_bps: Bps(750), // 75 bps/yr
            perp_funding_per_bar_bps: Bps(1),  // 0.1 bps/bar
            default_initial_margin_ratio: 0.15,
        }
    }
}

/// Executed fill record emitted by [`MultiAssetEventSimulator`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct MftSimulatedFill {
    /// Execution timestamp in UNIX nanoseconds.
    pub timestamp_ns: UnixNanos,
    /// Client order ID.
    pub client_order_id: ClientOrderId,
    /// Instrument symbol.
    pub symbol: SymbolId,
    /// Fill side.
    pub side: Side,
    /// Executed quantity in lots.
    pub qty_lots: i64,
    /// Executed price in floating currency units.
    pub fill_price: f64,
    /// Maker vs. Taker liquidity role.
    pub role: LiquidityRole,
    /// Explicit commission/rebate cash (positive = cost, negative = rebate).
    pub fee_cash: f64,
    /// Implicit spread + market-impact slippage cash.
    pub slippage_cash: f64,
}

/// Complete multi-asset intraday simulation telemetry and 4-part friction attribution.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct MftSimulationResult {
    /// Chronological event timestamps for equity & risk time series.
    pub timestamps_ns: Vec<u64>,
    /// Net mark-to-market account equity curve (after fees, slippage, borrow, and funding).
    pub net_equity_curve: Vec<f64>,
    /// Gross mark-to-market account equity curve (before fees, slippage, and funding).
    pub gross_equity_curve: Vec<f64>,
    /// Underwater percentage drawdown curve (`<= 0.0`, expressed as positive % in `[0, 100]` or signed; here non-negative `%` drop from peak).
    pub drawdown_pct_curve: Vec<f64>,
    /// Initial-margin utilization percentage (`0..100+`).
    pub margin_utilization_pct: Vec<f64>,
    /// Portfolio aggregate underlying delta exposure series (currency notional / delta-adjusted).
    pub net_delta_series: Vec<f64>,
    /// Portfolio aggregate parallel interest-rate `DV01` series (`USD / +1bp`).
    pub net_dv01_series: Vec<f64>,
    /// Portfolio aggregate credit-spread `CS01` series (`USD / +1bp`).
    pub net_cs01_series: Vec<f64>,
    /// Cumulative explicit exchange fees minus rebates in currency units.
    pub total_fees_cash: f64,
    /// Cumulative spread + square-root market-impact slippage in currency units.
    pub total_slippage_cash: f64,
    /// Cumulative net funding + carry + short-borrow cashflow (positive = net carry earned).
    pub net_funding_and_carry_cash: f64,
    /// Chronological executed fill blotter.
    pub fills: Vec<MftSimulatedFill>,
    /// Final signed position in lots per symbol.
    pub final_positions_lots: BTreeMap<String, i64>,
    /// Institutional return & tail-risk statistics (`Sharpe`, `Sortino`, `Calmar`, `CVaR`).
    pub risk_metrics: Option<PortfolioRiskMetrics>,
}

#[derive(Debug, Clone, Copy)]
struct WorkingMftOrder {
    client_order_id: ClientOrderId,
    symbol: SymbolId,
    side: Side,
    limit_price: Option<PriceTicks>,
    stop_trigger: Option<PriceTicks>,
    trailing_offset_ticks: Option<i64>,
    watermark_ticks: Option<i64>,
    qty: LotQty,
    tif: TimeInForce,
    oco_peer: Option<ClientOrderId>,
}

struct MftCtx<'a> {
    now_ns: UnixNanos,
    cash: f64,
    positions: &'a BTreeMap<SymbolId, i64>,
    commands: Vec<OrderCommand>,
}

impl StrategyContext for MftCtx<'_> {
    fn now_ns(&self) -> UnixNanos {
        self.now_ns
    }

    fn submit_command(&mut self, command: OrderCommand) {
        self.commands.push(command);
    }

    fn position_lots(&self, symbol: SymbolId) -> LotQty {
        LotQty(self.positions.get(&symbol).copied().unwrap_or(0))
    }

    fn cash_balance(&self) -> f64 {
        self.cash
    }
}

#[derive(Debug, Clone)]
enum MergedMftInput {
    Fundamental(FundamentalPoint),
    OptionChain(OptionChainSnapshot),
    Bar(Bar),
}

impl MergedMftInput {
    const fn timestamp_ns(&self) -> u64 {
        match self {
            Self::Fundamental(f) => f.known_at_ns.0,
            Self::OptionChain(c) => c.timestamp_ns.0,
            Self::Bar(b) => b.close_ns.0,
        }
    }

    const fn priority(&self) -> u8 {
        match self {
            Self::Fundamental(_) => 0,
            Self::OptionChain(_) => 1,
            Self::Bar(_) => 2,
        }
    }
}

/// Multi-asset intraday event-driven bar, PIT fundamental, option-chain, and contingent-order
/// simulator (`MFT`).
pub struct MultiAssetEventSimulator {
    config: MftSimulationConfig,
    instruments: BTreeMap<SymbolId, InstrumentSpec>,
    default_scale: TickScale,
}

impl core::fmt::Debug for MultiAssetEventSimulator {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("MultiAssetEventSimulator")
            .field("config", &self.config)
            .field("instrument_count", &self.instruments.len())
            .finish()
    }
}

impl MultiAssetEventSimulator {
    /// Creates a [`MultiAssetEventSimulator`] with `price_decimals` default scaling (e.g. `2` for `$0.01`).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `config.initial_cash <= 0` or `price_decimals > 9`.
    pub fn new(config: MftSimulationConfig, price_decimals: u32) -> Result<Self> {
        if !(config.initial_cash > 0.0 && config.initial_cash.is_finite()) {
            return Err(Error::invalid(
                "mft_sim.initial_cash",
                "initial_cash must be finite and > 0",
            ));
        }
        if !(config.periods_per_year > 0.0 && config.periods_per_year.is_finite()) {
            return Err(Error::invalid(
                "mft_sim.periods_per_year",
                "periods_per_year must be finite and > 0",
            ));
        }
        let default_scale = TickScale::standard_decimals(price_decimals)?;
        Ok(Self {
            config,
            instruments: BTreeMap::new(),
            default_scale,
        })
    }

    /// Registers an [`InstrumentSpec`] (enabling dated-futures multipliers, `SPAN` margins, bond/swap
    /// `DV01`, CDS `CS01`, or perpetual funding rules for `spec.symbol`).
    pub fn register_instrument(&mut self, spec: InstrumentSpec) {
        self.instruments.insert(spec.symbol, spec);
    }

    fn scale_for(&self, sym: SymbolId) -> TickScale {
        self.instruments
            .get(&sym)
            .map_or(self.default_scale, |s| s.scale)
    }

    fn multiplier_for(&self, sym: SymbolId) -> f64 {
        self.instruments
            .get(&sym)
            .and_then(|s| s.dated_future.map(|f| f.contract_multiplier))
            .unwrap_or(1.0)
            .max(1e-6)
    }

    fn margin_ratio_for(&self, sym: SymbolId) -> f64 {
        if let Some(spec) = self.instruments.get(&sym) {
            if let Some(fut) = spec.dated_future {
                return fut.initial_margin_bps.as_fraction().max(0.02);
            }
            if let Some(perp) = spec.perpetual {
                return (perp.maintenance_margin_bps.as_fraction() * 2.0).max(0.02);
            }
        }
        self.config.default_initial_margin_ratio.clamp(0.01, 1.0)
    }

    /// Runs `strategy` over multi-symbol `bars`, Point-in-Time `fundamentals`, and `option_chains`
    /// using the standalone [`AnalyticalMultiAssetValuator`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `bars` is empty.
    pub fn run<S: Strategy>(
        &self,
        strategy: &mut S,
        bars: &[Bar],
        fundamentals: &[FundamentalPoint],
        option_chains: &[OptionChainSnapshot],
    ) -> Result<MftSimulationResult> {
        let valuator = AnalyticalMultiAssetValuator::new(0.0425);
        self.run_with_valuator(strategy, bars, fundamentals, option_chains, &valuator)
    }

    /// Runs `strategy` using a custom [`MultiAssetValuationSource`] (such as `TenorQuant 0.2.0`).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `bars` is empty.
    #[allow(clippy::too_many_lines)]
    pub fn run_with_valuator<S: Strategy>(
        &self,
        strategy: &mut S,
        bars: &[Bar],
        fundamentals: &[FundamentalPoint],
        option_chains: &[OptionChainSnapshot],
        valuator: &dyn MultiAssetValuationSource,
    ) -> Result<MftSimulationResult> {
        if bars.is_empty() {
            return Err(Error::invalid(
                "mft_sim.bars",
                "MFT simulation requires at least one Bar",
            ));
        }

        let mut timeline =
            Vec::with_capacity(bars.len() + fundamentals.len() + option_chains.len());
        for f in fundamentals {
            timeline.push(MergedMftInput::Fundamental(f.clone()));
        }
        for c in option_chains {
            timeline.push(MergedMftInput::OptionChain(c.clone()));
        }
        for b in bars {
            timeline.push(MergedMftInput::Bar(*b));
        }
        timeline.sort_by_key(|ev| (ev.timestamp_ns(), ev.priority()));

        let start_ns = UnixNanos(timeline.first().map_or(0, MergedMftInput::timestamp_ns));
        let mut cash = self.config.initial_cash;
        let mut gross_cash = self.config.initial_cash;
        let mut total_fees = 0.0_f64;
        let mut total_slippage = 0.0_f64;
        let mut net_funding_carry = 0.0_f64;

        let mut positions: BTreeMap<SymbolId, i64> = BTreeMap::new();
        let mut last_marks: BTreeMap<SymbolId, f64> = BTreeMap::new();
        let mut working: Vec<WorkingMftOrder> = Vec::new();
        let mut pending_market: Vec<(ClientOrderId, SymbolId, Side, LotQty)> = Vec::new();
        let mut fills: Vec<MftSimulatedFill> = Vec::new();
        let mut next_cid = 1_u64;

        let mut timestamps_ns = Vec::new();
        let mut net_equity_curve = Vec::new();
        let mut gross_equity_curve = Vec::new();
        let mut drawdown_pct_curve = Vec::new();
        let mut margin_utilization_pct = Vec::new();
        let mut net_delta_series = Vec::new();
        let mut net_dv01_series = Vec::new();
        let mut net_cs01_series = Vec::new();
        let mut peak_equity = self.config.initial_cash;

        let ingest_commands =
            |cmds: Vec<OrderCommand>,
             now_ns: UnixNanos,
             next_cid: &mut u64,
             working: &mut Vec<WorkingMftOrder>,
             pending_market: &mut Vec<(ClientOrderId, SymbolId, Side, LotQty)>| {
                let _ = now_ns;
                for cmd in cmds {
                    match cmd {
                        OrderCommand::Submit {
                            symbol,
                            side,
                            order_type,
                            qty,
                            tif,
                            ..
                        } => {
                            if qty.0 <= 0 {
                                continue;
                            }
                            let cid = ClientOrderId(*next_cid);
                            *next_cid = next_cid.saturating_add(1);
                            match order_type {
                                OrderType::Market | OrderType::MidpointPeg { limit_cap: None } => {
                                    pending_market.push((cid, symbol, side, qty));
                                }
                                OrderType::Limit { limit_price }
                                | OrderType::MidpointPeg {
                                    limit_cap: Some(limit_price),
                                } => {
                                    working.push(WorkingMftOrder {
                                        client_order_id: cid,
                                        symbol,
                                        side,
                                        limit_price: Some(limit_price),
                                        stop_trigger: None,
                                        trailing_offset_ticks: None,
                                        watermark_ticks: None,
                                        qty,
                                        tif,
                                        oco_peer: None,
                                    });
                                }
                            }
                        }
                        OrderCommand::SubmitContingent {
                            symbol,
                            side,
                            trigger_price,
                            limit_price,
                            trailing_offset_ticks,
                            qty,
                            tif,
                            ..
                        } => {
                            if qty.0 <= 0 {
                                continue;
                            }
                            let cid = ClientOrderId(*next_cid);
                            *next_cid = next_cid.saturating_add(1);
                            working.push(WorkingMftOrder {
                                client_order_id: cid,
                                symbol,
                                side,
                                limit_price,
                                stop_trigger: Some(trigger_price),
                                trailing_offset_ticks,
                                watermark_ticks: Some(trigger_price.0),
                                qty,
                                tif,
                                oco_peer: None,
                            });
                        }
                        OrderCommand::SubmitBracket {
                            symbol,
                            entry_side,
                            entry_limit_price,
                            take_profit_price,
                            stop_loss_price,
                            qty,
                            ..
                        } => {
                            if qty.0 <= 0 {
                                continue;
                            }
                            let entry_cid = ClientOrderId(*next_cid);
                            let tp_cid = ClientOrderId(*next_cid + 1);
                            let sl_cid = ClientOrderId(*next_cid + 2);
                            *next_cid = next_cid.saturating_add(3);
                            if let Some(lpx) = entry_limit_price {
                                working.push(WorkingMftOrder {
                                    client_order_id: entry_cid,
                                    symbol,
                                    side: entry_side,
                                    limit_price: Some(lpx),
                                    stop_trigger: None,
                                    trailing_offset_ticks: None,
                                    watermark_ticks: None,
                                    qty,
                                    tif: TimeInForce::Gtc,
                                    oco_peer: None,
                                });
                            } else {
                                pending_market.push((entry_cid, symbol, entry_side, qty));
                            }
                            let exit_side = entry_side.opposite();
                            working.push(WorkingMftOrder {
                                client_order_id: tp_cid,
                                symbol,
                                side: exit_side,
                                limit_price: Some(take_profit_price),
                                stop_trigger: None,
                                trailing_offset_ticks: None,
                                watermark_ticks: None,
                                qty,
                                tif: TimeInForce::Gtc,
                                oco_peer: Some(sl_cid),
                            });
                            working.push(WorkingMftOrder {
                                client_order_id: sl_cid,
                                symbol,
                                side: exit_side,
                                limit_price: None,
                                stop_trigger: Some(stop_loss_price),
                                trailing_offset_ticks: None,
                                watermark_ticks: None,
                                qty,
                                tif: TimeInForce::Gtc,
                                oco_peer: Some(tp_cid),
                            });
                        }
                        OrderCommand::Amend {
                            client_order_id,
                            new_limit_price,
                            new_qty,
                        } => {
                            if let Some(ord) = working
                                .iter_mut()
                                .find(|o| o.client_order_id == client_order_id)
                            {
                                if let Some(px) = new_limit_price {
                                    ord.limit_price = Some(px);
                                }
                                if let Some(q) = new_qty
                                    && q.0 > 0
                                {
                                    ord.qty = q;
                                }
                            }
                        }
                        OrderCommand::Cancel { client_order_id } => {
                            working.retain(|o| o.client_order_id != client_order_id);
                        }
                        OrderCommand::CancelAll { symbol } => {
                            working.retain(|o| symbol.is_some_and(|s| o.symbol != s));
                        }
                    }
                }
            };

        // Initialize strategy (`on_start`)
        {
            let mut ctx = MftCtx {
                now_ns: start_ns,
                cash,
                positions: &positions,
                commands: Vec::new(),
            };
            strategy.on_start(&mut ctx);
            ingest_commands(
                ctx.commands,
                start_ns,
                &mut next_cid,
                &mut working,
                &mut pending_market,
            );
        }

        for item in &timeline {
            match item {
                MergedMftInput::Fundamental(point) => {
                    let mut ctx = MftCtx {
                        now_ns: point.known_at_ns,
                        cash,
                        positions: &positions,
                        commands: Vec::new(),
                    };
                    strategy.on_fundamental(&mut ctx, point);
                    ingest_commands(
                        ctx.commands,
                        point.known_at_ns,
                        &mut next_cid,
                        &mut working,
                        &mut pending_market,
                    );
                }
                MergedMftInput::OptionChain(chain) => {
                    let mut ctx = MftCtx {
                        now_ns: chain.timestamp_ns,
                        cash,
                        positions: &positions,
                        commands: Vec::new(),
                    };
                    strategy.on_option_chain(&mut ctx, chain);
                    ingest_commands(
                        ctx.commands,
                        chain.timestamp_ns,
                        &mut next_cid,
                        &mut working,
                        &mut pending_market,
                    );
                }
                MergedMftInput::Bar(bar) => {
                    let scale = self.scale_for(bar.symbol);
                    let mult = self.multiplier_for(bar.symbol);
                    let open_px = scale.ticks_to_price_f64(bar.open).max(1e-6);
                    let high_px = scale.ticks_to_price_f64(bar.high).max(open_px);
                    let low_px = scale.ticks_to_price_f64(bar.low).min(open_px).max(1e-6);
                    let close_px = scale.ticks_to_price_f64(bar.close).max(1e-6);
                    let bar_vol = (bar.volume.0.max(1)) as f64;
                    let intrabar_vol = ((high_px - low_px) / open_px).clamp(0.0001, 0.25);

                    let mut bar_fills: Vec<(ClientOrderId, PriceTicks, LotQty)> = Vec::new();

                    // 1. Execute queued market orders at bar open + half-spread + square-root impact
                    let mut remaining_mkt = Vec::new();
                    for (cid, sym, side, qty) in pending_market.drain(..) {
                        if sym != bar.symbol {
                            remaining_mkt.push((cid, sym, side, qty));
                            continue;
                        }
                        let part = ((qty.0 as f64) / bar_vol).clamp(0.0, 1.0);
                        let impact_frac = self.config.half_spread_bps.as_fraction()
                            + self.config.sqrt_impact_eta * intrabar_vol * libm::sqrt(part);
                        let exec_px = open_px * (1.0 + (side.sign() as f64) * impact_frac);
                        let notional = exec_px * (qty.0 as f64) * mult;
                        let slip_cash = (open_px * impact_frac) * (qty.0 as f64) * mult;
                        let fee_cash = notional * self.config.fees.rate_for(LiquidityRole::Taker);

                        *positions.entry(sym).or_insert(0) += side.sign() * qty.0;
                        cash -= (side.sign() as f64) * notional + fee_cash;
                        gross_cash -= (side.sign() as f64) * (open_px * (qty.0 as f64) * mult);
                        total_fees += fee_cash;
                        total_slippage += slip_cash;

                        let fill_ticks = scale
                            .price_f64_to_ticks_nearest(exec_px)
                            .unwrap_or(bar.open);
                        fills.push(MftSimulatedFill {
                            timestamp_ns: bar.open_ns,
                            client_order_id: cid,
                            symbol: sym,
                            side,
                            qty_lots: qty.0,
                            fill_price: exec_px,
                            role: LiquidityRole::Taker,
                            fee_cash,
                            slippage_cash: slip_cash,
                        });
                        bar_fills.push((cid, fill_ticks, qty));
                    }
                    pending_market = remaining_mkt;

                    // 2. Evaluate resting Limit, Stop, TrailingStop, and OCO Bracket orders against [Low, High]
                    let mut canceled_peers: Vec<ClientOrderId> = Vec::new();
                    let mut kept_working = Vec::with_capacity(working.len());
                    for mut ord in working.drain(..) {
                        if canceled_peers.contains(&ord.client_order_id) {
                            continue;
                        }
                        if ord.symbol != bar.symbol {
                            kept_working.push(ord);
                            continue;
                        }
                        // Update trailing stop watermark if configured
                        if let Some(offset) = ord.trailing_offset_ticks
                            && offset > 0
                        {
                            match ord.side {
                                Side::Sell => {
                                    let best_hi = ord
                                        .watermark_ticks
                                        .map_or(bar.high.0, |w| w.max(bar.high.0));
                                    ord.watermark_ticks = Some(best_hi);
                                    ord.stop_trigger = Some(PriceTicks(best_hi - offset));
                                }
                                Side::Buy => {
                                    let best_lo =
                                        ord.watermark_ticks.map_or(bar.low.0, |w| w.min(bar.low.0));
                                    ord.watermark_ticks = Some(best_lo);
                                    ord.stop_trigger = Some(PriceTicks(best_lo + offset));
                                }
                            }
                        }

                        let mut matched: Option<(f64, LiquidityRole)> = None;
                        if let Some(trig) = ord.stop_trigger {
                            let triggered = match ord.side {
                                Side::Buy => bar.high >= trig,
                                Side::Sell => bar.low <= trig,
                            };
                            if triggered {
                                let trig_px = scale.ticks_to_price_f64(trig);
                                if let Some(lmt) = ord.limit_price {
                                    let lmt_px = scale.ticks_to_price_f64(lmt);
                                    let within = match ord.side {
                                        Side::Buy => low_px <= lmt_px,
                                        Side::Sell => high_px >= lmt_px,
                                    };
                                    if within {
                                        matched = Some((lmt_px, LiquidityRole::Taker));
                                    }
                                } else {
                                    let slip = self.config.half_spread_bps.as_fraction();
                                    let px = trig_px * (1.0 + (ord.side.sign() as f64) * slip);
                                    matched = Some((px, LiquidityRole::Taker));
                                }
                            }
                        } else if let Some(lmt) = ord.limit_price {
                            let hit = match ord.side {
                                Side::Buy => bar.low <= lmt,
                                Side::Sell => bar.high >= lmt,
                            };
                            if hit {
                                matched =
                                    Some((scale.ticks_to_price_f64(lmt), LiquidityRole::Maker));
                            }
                        }

                        if let Some((exec_px, role)) = matched {
                            let notional = exec_px * (ord.qty.0 as f64) * mult;
                            let fee_cash = notional * self.config.fees.rate_for(role);
                            let slip_cash = if role == LiquidityRole::Taker {
                                (exec_px - close_px).abs() * (ord.qty.0 as f64) * mult * 0.25
                            } else {
                                0.0
                            };
                            *positions.entry(ord.symbol).or_insert(0) +=
                                ord.side.sign() * ord.qty.0;
                            cash -= (ord.side.sign() as f64) * notional + fee_cash;
                            gross_cash -= (ord.side.sign() as f64) * notional;
                            total_fees += fee_cash;
                            total_slippage += slip_cash;

                            let fill_ticks = scale
                                .price_f64_to_ticks_nearest(exec_px)
                                .unwrap_or(bar.close);
                            fills.push(MftSimulatedFill {
                                timestamp_ns: bar.close_ns,
                                client_order_id: ord.client_order_id,
                                symbol: ord.symbol,
                                side: ord.side,
                                qty_lots: ord.qty.0,
                                fill_price: exec_px,
                                role,
                                fee_cash,
                                slippage_cash: slip_cash,
                            });
                            bar_fills.push((ord.client_order_id, fill_ticks, ord.qty));
                            if let Some(peer) = ord.oco_peer {
                                canceled_peers.push(peer);
                            }
                        } else if !matches!(ord.tif, TimeInForce::Ioc | TimeInForce::Fok) {
                            kept_working.push(ord);
                        }
                    }
                    if !canceled_peers.is_empty() {
                        kept_working.retain(|o| !canceled_peers.contains(&o.client_order_id));
                    }
                    working = kept_working;

                    // 3. Apply funding / short-borrow / carry accrual on active symbol position
                    let cur_lots = positions.get(&bar.symbol).copied().unwrap_or(0);
                    if cur_lots != 0 {
                        let pos_notional = (cur_lots as f64) * close_px * mult;
                        let is_perp = self
                            .instruments
                            .get(&bar.symbol)
                            .and_then(|s| s.perpetual)
                            .is_some();
                        let carry_cash = if is_perp {
                            // Long pays positive funding, short receives positive funding
                            -pos_notional * self.config.perp_funding_per_bar_bps.as_fraction()
                        } else if cur_lots < 0 {
                            -pos_notional.abs()
                                * (self.config.short_borrow_annual_bps.as_fraction()
                                    / self.config.periods_per_year)
                        } else {
                            0.0
                        };
                        cash += carry_cash;
                        net_funding_carry += carry_cash;
                    }

                    last_marks.insert(bar.symbol, close_px);

                    // 4. Deliver fills & `on_bar` to strategy
                    for (cid, fpx, fqty) in bar_fills {
                        let mut ctx = MftCtx {
                            now_ns: bar.close_ns,
                            cash,
                            positions: &positions,
                            commands: Vec::new(),
                        };
                        strategy.on_fill(&mut ctx, cid, fpx, fqty);
                        ingest_commands(
                            ctx.commands,
                            bar.close_ns,
                            &mut next_cid,
                            &mut working,
                            &mut pending_market,
                        );
                    }
                    {
                        let mut ctx = MftCtx {
                            now_ns: bar.close_ns,
                            cash,
                            positions: &positions,
                            commands: Vec::new(),
                        };
                        strategy.on_bar(&mut ctx, bar);
                        // Execute immediate `Market` orders submitted inside `on_bar` at `close_px`
                        let mut deferred = Vec::new();
                        for cmd in ctx.commands {
                            if let OrderCommand::Submit {
                                symbol,
                                side,
                                order_type:
                                    OrderType::Market | OrderType::MidpointPeg { limit_cap: None },
                                qty,
                                ..
                            } = cmd
                                && qty.0 > 0
                                && let Some(&mk) = last_marks.get(&symbol)
                            {
                                let cid = ClientOrderId(next_cid);
                                next_cid = next_cid.saturating_add(1);
                                let sym_mult = self.multiplier_for(symbol);
                                let part = if symbol == bar.symbol {
                                    ((qty.0 as f64) / bar_vol).clamp(0.0, 1.0)
                                } else {
                                    0.001
                                };
                                let impact_frac = self.config.half_spread_bps.as_fraction()
                                    + self.config.sqrt_impact_eta * intrabar_vol * libm::sqrt(part);
                                let exec_px = mk * (1.0 + (side.sign() as f64) * impact_frac);
                                let notional = exec_px * (qty.0 as f64) * sym_mult;
                                let slip_cash = (mk * impact_frac) * (qty.0 as f64) * sym_mult;
                                let fee_cash =
                                    notional * self.config.fees.rate_for(LiquidityRole::Taker);

                                *positions.entry(symbol).or_insert(0) += side.sign() * qty.0;
                                cash -= (side.sign() as f64) * notional + fee_cash;
                                gross_cash -=
                                    (side.sign() as f64) * (mk * (qty.0 as f64) * sym_mult);
                                total_fees += fee_cash;
                                total_slippage += slip_cash;

                                fills.push(MftSimulatedFill {
                                    timestamp_ns: bar.close_ns,
                                    client_order_id: cid,
                                    symbol,
                                    side,
                                    qty_lots: qty.0,
                                    fill_price: exec_px,
                                    role: LiquidityRole::Taker,
                                    fee_cash,
                                    slippage_cash: slip_cash,
                                });
                            } else {
                                deferred.push(cmd);
                            }
                        }
                        ingest_commands(
                            deferred,
                            bar.close_ns,
                            &mut next_cid,
                            &mut working,
                            &mut pending_market,
                        );
                    }

                    // 5. Mark-to-market portfolio equity, margin, and multi-asset Greeks/DV01/CS01
                    let mut pos_val = 0.0_f64;
                    let mut req_margin = 0.0_f64;
                    let mut agg_delta = 0.0_f64;
                    let mut agg_dv01 = 0.0_f64;
                    let mut agg_cs01 = 0.0_f64;

                    for (&sym, &lots) in &positions {
                        if lots == 0 {
                            continue;
                        }
                        let mk = last_marks.get(&sym).copied().unwrap_or(close_px);
                        let smult = self.multiplier_for(sym);
                        let notional = (lots as f64) * mk * smult;
                        pos_val += notional;
                        req_margin += notional.abs() * self.margin_ratio_for(sym);

                        if let Some(spec) = self.instruments.get(&sym)
                            && let Ok(v) = valuator.value_instrument(spec, mk, 0.0, bar.close_ns)
                        {
                            agg_delta += (lots as f64) * v.delta * mk;
                            agg_dv01 += (lots as f64) * v.dv01;
                            agg_cs01 += (lots as f64) * v.cs01;
                        } else {
                            agg_delta += notional;
                        }
                    }

                    let net_eq = cash + pos_val;
                    let gross_eq = gross_cash + pos_val;
                    if net_eq > peak_equity {
                        peak_equity = net_eq;
                    }
                    let dd_pct = if peak_equity > 1e-9 {
                        ((peak_equity - net_eq) / peak_equity * 100.0).max(0.0)
                    } else {
                        0.0
                    };
                    let margin_pct = if net_eq > 1e-6 {
                        (req_margin / net_eq * 100.0).max(0.0)
                    } else {
                        100.0
                    };

                    timestamps_ns.push(bar.close_ns.0);
                    net_equity_curve.push(net_eq);
                    gross_equity_curve.push(gross_eq);
                    drawdown_pct_curve.push(dd_pct);
                    margin_utilization_pct.push(margin_pct);
                    net_delta_series.push(agg_delta);
                    net_dv01_series.push(agg_dv01);
                    net_cs01_series.push(agg_cs01);
                }
            }
        }

        // Shutdown callback (`on_stop`)
        let end_ns = UnixNanos(timestamps_ns.last().copied().unwrap_or(start_ns.0));
        {
            let mut ctx = MftCtx {
                now_ns: end_ns,
                cash,
                positions: &positions,
                commands: Vec::new(),
            };
            strategy.on_stop(&mut ctx);
        }

        let returns: Vec<f64> = net_equity_curve
            .windows(2)
            .map(|w| {
                if w[0].abs() > 1e-9 {
                    (w[1] - w[0]) / w[0]
                } else {
                    0.0
                }
            })
            .collect();
        let risk_metrics = if returns.len() >= 2 {
            PortfolioRiskMetrics::from_returns(&returns, self.config.periods_per_year, 0.0).ok()
        } else {
            None
        };

        let final_positions_lots = positions
            .into_iter()
            .filter(|&(_, q)| q != 0)
            .map(|(s, q)| (s.to_string(), q))
            .collect();

        Ok(MftSimulationResult {
            timestamps_ns,
            net_equity_curve,
            gross_equity_curve,
            drawdown_pct_curve,
            margin_utilization_pct,
            net_delta_series,
            net_dv01_series,
            net_cs01_series,
            total_fees_cash: total_fees,
            total_slippage_cash: total_slippage,
            net_funding_and_carry_cash: net_funding_carry,
            fills,
            final_positions_lots,
            risk_metrics,
        })
    }
}
