use stratyx::book::OrderFlags;
use stratyx::prelude::*;

#[derive(Default)]
struct PostOnlyMaker {
    step: u64,
    inv: i64,
    sides: Vec<Side>,
}

impl EngineStrategy for PostOnlyMaker {
    fn on_book_top<C: StrategyContext>(
        &mut self,
        ctx: &mut C,
        symbol: SymbolId,
        bbo: TopOfBook,
    ) {
        self.step += 1;
        if self.step % 25 == 1 {
            ctx.submit_command(OrderCommand::CancelAll {
                symbol: Some(symbol),
            });
            let flags = OrderFlags {
                post_only: true,
                post_only_slide: false,
                display_qty: None,
            };
            if bbo.microprice_ticks() >= bbo.mid_ticks() && self.inv < 60 {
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
            if bbo.microprice_ticks() <= bbo.mid_ticks() && self.inv > -60 {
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

#[derive(Default)]
struct CrossingGuard {
    step: u64,
}

impl EngineStrategy for CrossingGuard {
    fn on_book_top<C: StrategyContext>(
        &mut self,
        ctx: &mut C,
        symbol: SymbolId,
        bbo: TopOfBook,
    ) {
        self.step += 1;
        if self.step % 40 == 1 {
            ctx.submit_command(OrderCommand::Submit {
                venue: VenueId(1),
                symbol,
                side: Side::Buy,
                order_type: OrderType::Limit {
                    limit_price: bbo.ask.price,
                },
                qty: LotQty(20),
                tif: TimeInForce::Gtc,
                flags: OrderFlags {
                    post_only: true,
                    post_only_slide: false,
                    display_qty: None,
                },
            });
        }
    }
}

fn main() -> Result<()> {
    let feed = datasets::l3_equity_feed()?;
    let mut m_strat = PostOnlyMaker::default();
    let maker = feed
        .replay_custom("Post-Only Maker", &mut m_strat)
        .build()?;
    let mut g_strat = CrossingGuard::default();
    let guard = feed.replay_custom("Crossing Guard", &mut g_strat).build()?;

    println!(
        "Passive post-only -> Fills: {} | Maker: {:.1}% | Net PnL: ${:.2}",
        maker.results.fill_count,
        maker.results.maker_fill_ratio * 100.0,
        maker.results.net_pnl_cash
    );
    println!(
        "Marketable post-only fills (rejected at touch): {}",
        guard.results.fill_count
    );
    maker.show()?;
    Ok(())
}
