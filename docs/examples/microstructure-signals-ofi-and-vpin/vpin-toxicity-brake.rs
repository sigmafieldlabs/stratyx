use stratyx::book::OrderFlags;
use stratyx::prelude::*;

#[derive(Default)]
struct VpinToxicityMaker {
    steps: usize,
    fills: usize,
    tox_ema: f64,
    inv_lots: i64,
    sides: Vec<Side>,
}

impl EngineStrategy for VpinToxicityMaker {
    fn on_book_top<C: StrategyContext>(
        &mut self,
        ctx: &mut C,
        symbol: SymbolId,
        bbo: TopOfBook,
    ) {
        self.tox_ema = 0.85 * self.tox_ema + 0.15 * bbo.queue_imbalance().abs();
        self.steps += 1;
        if !self.steps.is_multiple_of(6) {
            return;
        }
        ctx.submit_command(OrderCommand::CancelAll {
            symbol: Some(symbol),
        });
        let widen = if self.tox_ema > 0.30 { 2 } else { 0 };
        let flags = OrderFlags {
            post_only: true,
            post_only_slide: false,
            display_qty: None,
        };
        if self.inv_lots < 60 {
            self.sides.push(Side::Buy);
            ctx.submit_command(OrderCommand::Submit {
                venue: VenueId(1),
                symbol,
                side: Side::Buy,
                order_type: OrderType::Limit {
                    limit_price: PriceTicks(bbo.bid.price.0 - widen),
                },
                qty: LotQty(15),
                tif: TimeInForce::Gtc,
                flags,
            });
        }
        if self.inv_lots > -60 {
            self.sides.push(Side::Sell);
            ctx.submit_command(OrderCommand::Submit {
                venue: VenueId(1),
                symbol,
                side: Side::Sell,
                order_type: OrderType::Limit {
                    limit_price: PriceTicks(bbo.ask.price.0 + widen),
                },
                qty: LotQty(15),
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
        self.fills += 1;
    }
}

fn main() -> Result<()> {
    let feed = datasets::l3_equity_feed()?;
    let mut maker = VpinToxicityMaker::default();
    let run = feed
        .replay_custom("VpinToxicityMaker", &mut maker)
        .build()?;
    println!("{run}");
    run.show()?;
    println!(
        "tracked_fills={} | final_tox={:.3}",
        maker.fills, maker.tox_ema
    );
    Ok(())
}
