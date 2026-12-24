use stratyx::book::OrderFlags;
use stratyx::prelude::*;

#[derive(Default)]
struct SweepMaker {
    guarded: bool,
    step: u64,
    inv: i64,
    sides: Vec<Side>,
}

impl EngineStrategy for SweepMaker {
    fn on_book_top<C: StrategyContext>(
        &mut self,
        ctx: &mut C,
        symbol: SymbolId,
        bbo: TopOfBook,
    ) {
        self.step += 1;
        let cadence = if self.guarded { 15 } else { 30 };
        if self.step % cadence != 1 {
            return;
        }
        ctx.submit_command(OrderCommand::CancelAll {
            symbol: Some(symbol),
        });
        let flags = OrderFlags {
            post_only: true,
            post_only_slide: false,
            display_qty: None,
        };
        let imb = bbo.queue_imbalance();
        if !self.guarded || (imb > -0.10 && self.inv < 40) {
            self.sides.push(Side::Buy);
            ctx.submit_command(OrderCommand::Submit {
                venue: VenueId(1),
                symbol,
                side: Side::Buy,
                order_type: OrderType::Limit {
                    limit_price: bbo.bid.price,
                },
                qty: LotQty(20),
                tif: TimeInForce::Gtc,
                flags,
            });
        }
        if !self.guarded || (imb < 0.10 && self.inv > -40) {
            self.sides.push(Side::Sell);
            ctx.submit_command(OrderCommand::Submit {
                venue: VenueId(1),
                symbol,
                side: Side::Sell,
                order_type: OrderType::Limit {
                    limit_price: bbo.ask.price,
                },
                qty: LotQty(20),
                tif: TimeInForce::Gtc,
                flags,
            });
        }
    }

    fn on_fill<C: StrategyContext>(
        &mut self,
        _ctx: &mut C,
        cid: ClientOrderId,
        _px: PriceTicks,
        qty: LotQty,
    ) {
        let side = self
            .sides
            .get((cid.0.saturating_sub(1)) as usize)
            .copied()
            .unwrap_or(Side::Buy);
        self.inv += side.sign() * qty.0;
    }
}

fn main() -> Result<()> {
    let feed = datasets::l3_equity_feed()?;
    let mut u_strat = SweepMaker::default();
    let raw = feed
        .replay_custom("Unguarded Maker", &mut u_strat)
        .build()?;
    let mut g_strat = SweepMaker {
        guarded: true,
        ..SweepMaker::default()
    };
    let safe = feed
        .replay_custom("Sweep-Guarded Maker", &mut g_strat)
        .build()?;

    println!(
        "Unguarded     -> Fills: {} | Maker: {:.1}% | Net PnL: ${:.2}",
        raw.results.fill_count,
        raw.results.maker_fill_ratio * 100.0,
        raw.results.net_pnl_cash
    );
    println!(
        "Sweep-guarded -> Fills: {} | Maker: {:.1}% | Net PnL: ${:.2}",
        safe.results.fill_count,
        safe.results.maker_fill_ratio * 100.0,
        safe.results.net_pnl_cash
    );
    safe.show()?;
    Ok(())
}
