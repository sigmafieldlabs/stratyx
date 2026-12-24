use stratyx::book::OrderFlags;
use stratyx::prelude::*;

#[derive(Default)]
struct MicropriceSniper {
    ticks: usize,
    filled_lots: i64,
    inv_lots: i64,
    sides: Vec<Side>,
}

impl EngineStrategy for MicropriceSniper {
    fn on_book_top<C: StrategyContext>(
        &mut self,
        ctx: &mut C,
        symbol: SymbolId,
        bbo: TopOfBook,
    ) {
        self.ticks += 1;
        if !self.ticks.is_multiple_of(8) {
            return;
        }
        ctx.submit_command(OrderCommand::CancelAll {
            symbol: Some(symbol),
        });
        let edge = bbo.microprice_ticks() - bbo.mid_ticks();
        let flags = OrderFlags {
            post_only: true,
            post_only_slide: false,
            display_qty: None,
        };
        if edge > 0.35 && self.inv_lots < 40 {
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
        } else if edge < -0.35 && self.inv_lots > -40 {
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
        self.inv_lots += side.sign() * qty.0;
        self.filled_lots += qty.0;
    }
}

fn main() -> Result<()> {
    let feed = datasets::l3_equity_feed()?;
    let mut sniper = MicropriceSniper::default();
    let run = feed
        .replay_custom("MicropriceSniper", &mut sniper)
        .build()?;
    println!("{run}");
    run.show()?;
    println!(
        "filled_lots={} | net_pnl=${:.2}",
        sniper.filled_lots, run.results.net_pnl_cash
    );
    Ok(())
}
