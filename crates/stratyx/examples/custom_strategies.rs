//! Authoring and backtesting custom strategies in Stratyx:
//! 1. Event-driven Level-3 microstructure strategy (`impl Strategy` + `feed.replay_custom`);
//! 2. Zero-lookahead causal multi-asset strategy (`universe.custom_strategy`) entering a `DSR` &
//!    `CSCV / PBO` tournament (`universe.compare`) alongside built-in statistical-arbitrage models.

use std::io::Write as _;

use stratyx::book::{OrderFlags, TopOfBook};
use stratyx::prelude::*;
use stratyx::strategy::{OrderCommand, Strategy, StrategyContext};

struct ImbalanceSkewMaker {
    symbol: SymbolId,
    quote_lots: i64,
    max_inventory_lots: i64,
    inventory_lots: i64,
    submitted_sides: Vec<Side>,
}

impl ImbalanceSkewMaker {
    const fn new(symbol: SymbolId, quote_lots: i64, max_inventory_lots: i64) -> Self {
        Self {
            symbol,
            quote_lots,
            max_inventory_lots,
            inventory_lots: 0,
            submitted_sides: Vec::new(),
        }
    }

    fn submit_post_only<C: StrategyContext>(&mut self, ctx: &mut C, side: Side, price: PriceTicks) {
        self.submitted_sides.push(side);
        ctx.submit_command(OrderCommand::Submit {
            venue: VenueId(1),
            symbol: self.symbol,
            side,
            order_type: OrderType::Limit { limit_price: price },
            qty: LotQty(self.quote_lots),
            tif: TimeInForce::Gtc,
            flags: OrderFlags {
                post_only: true,
                post_only_slide: true,
                display_qty: None,
            },
        });
    }
}

impl Strategy for ImbalanceSkewMaker {
    fn on_book_top<C: StrategyContext>(&mut self, ctx: &mut C, _symbol: SymbolId, bbo: TopOfBook) {
        ctx.submit_command(OrderCommand::CancelAll {
            symbol: Some(self.symbol),
        });
        let imb = bbo.queue_imbalance();
        let inv_skew_ticks = self.inventory_lots / self.quote_lots.max(1);

        if imb > -0.45 && self.inventory_lots < self.max_inventory_lots {
            let bid_px = PriceTicks((bbo.bid.price.0 - inv_skew_ticks.max(0)).max(1));
            self.submit_post_only(ctx, Side::Buy, bid_px);
        }
        if imb < 0.45 && self.inventory_lots > -self.max_inventory_lots {
            let ask_px = PriceTicks(bbo.ask.price.0 + (-inv_skew_ticks).max(0));
            self.submit_post_only(ctx, Side::Sell, ask_px);
        }
    }

    fn on_fill<C: StrategyContext>(
        &mut self,
        _ctx: &mut C,
        client_order_id: ClientOrderId,
        _fill_price: PriceTicks,
        fill_qty: LotQty,
    ) {
        let idx = (client_order_id.0.saturating_sub(1)) as usize;
        let side = self.submitted_sides.get(idx).copied().unwrap_or(Side::Buy);
        self.inventory_lots += side.sign() * fill_qty.0;
    }
}

fn main() -> Result<()> {
    // 1. Custom Event-Driven L3 Microstructure Replay
    let feed = datasets::l3_equity_feed()?;
    let mut maker = ImbalanceSkewMaker::new(feed.symbol(), 20, 160);
    let risk = RiskPolicy::builder()
        .max_order_lots(250)
        .max_position_lots(1_000)
        .price_collar_whole_bps(150)
        .build()?;

    let l3_replay = feed
        .replay_custom("Custom Imbalance-Skew Maker", &mut maker)
        .latency(LatencyProfile::colocated_micros())
        .risk_policy(risk)
        .build()?;

    // 2. Custom Zero-Lookahead Causal Multi-Asset Strategy + DSR / CSCV Tournament
    let universe = datasets::multi_asset_universe()?;
    let custom_alpha = universe.custom_strategy("Custom PIT Value + Reversal", |ctx| {
        let n = ctx.n_assets();
        if ctx.period_index() < 2 || n == 0 {
            return vec![0.0; n];
        }
        let prev_closes =
            &ctx.price_history()[(ctx.period_index() - 1) * n..ctx.period_index() * n];
        let mut scores = Vec::with_capacity(n);
        for (i, &sym) in ctx.symbols().iter().enumerate() {
            let ret_1 = (ctx.close_prices()[i] / prev_closes[i].max(1e-9)) - 1.0;
            let eps_yield =
                ctx.fundamental(sym, "eps").unwrap_or(0.0) / ctx.close_prices()[i].max(1.0);
            scores.push(0.65 * eps_yield - 0.35 * ret_1);
        }
        let mean = scores.iter().sum::<f64>() / (n as f64);
        let centered: Vec<f64> = scores.into_iter().map(|s| s - mean).collect();
        let gross: f64 = centered.iter().map(|s| s.abs()).sum::<f64>().max(1e-9);
        centered.into_iter().map(|s| s / gross).collect()
    })?;

    let tournament = universe.compare(&[
        ("Custom PIT + Reversal", custom_alpha),
        (
            "Kalman Dynamic Pairs",
            StrategySpec::kalman_pairs().build()?,
        ),
        (
            "Johansen VECM Basket",
            StrategySpec::johansen_basket(14, 1.5, 0.3, 1.0)?,
        ),
    ])?;

    let mut out = std::io::stdout().lock();
    writeln!(out, "{l3_replay}").map_err(|e| Error::invalid("stdout", e.to_string()))?;
    writeln!(out, "{tournament}").map_err(|e| Error::invalid("stdout", e.to_string()))?;
    Ok(())
}
