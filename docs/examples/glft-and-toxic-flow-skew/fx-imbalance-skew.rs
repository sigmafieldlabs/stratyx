use stratyx::book::OrderFlags;
use stratyx::prelude::*;

#[derive(Default)]
struct FxSkewMaker {
    step: u64,
    inv: i64,
    sides: Vec<Side>,
}

impl EngineStrategy for FxSkewMaker {
    fn on_book_top<C: StrategyContext>(
        &mut self,
        ctx: &mut C,
        symbol: SymbolId,
        bbo: TopOfBook,
    ) {
        self.step += 1;
        if self.step % 12 != 1 {
            return;
        }
        ctx.submit_command(OrderCommand::CancelAll {
            symbol: Some(symbol),
        });
        let imb = bbo.queue_imbalance();
        let bid_off = i64::from(imb < -0.10);
        let ask_off = i64::from(imb > 0.10);
        let flags = OrderFlags {
            post_only: true,
            post_only_slide: false,
            display_qty: None,
        };
        if self.inv < 60 {
            self.sides.push(Side::Buy);
            ctx.submit_command(OrderCommand::Submit {
                venue: VenueId(1),
                symbol,
                side: Side::Buy,
                order_type: OrderType::Limit {
                    limit_price: PriceTicks(bbo.bid.price.0 - bid_off),
                },
                qty: LotQty(20),
                tif: TimeInForce::Gtc,
                flags,
            });
        }
        if self.inv > -60 {
            self.sides.push(Side::Sell);
            ctx.submit_command(OrderCommand::Submit {
                venue: VenueId(1),
                symbol,
                side: Side::Sell,
                order_type: OrderType::Limit {
                    limit_price: PriceTicks(bbo.ask.price.0 + ask_off),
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
    let fx_feed = datasets::l3_fx_spot_feed()?;
    let spec = StrategySpec::glft()
        .risk_aversion(0.8)
        .sigma_ticks(0.5)
        .arrival_intensity(2.5, 1.5)
        .inventory_bounds(20, 80)
        .build()?;
    let glft = fx_feed.replay(spec).build()?;
    let mut skew = FxSkewMaker::default();
    let custom = fx_feed
        .replay_custom("FX Imbalance Skew", &mut skew)
        .build()?;

    for (label, run) in [("EURUSD GLFT  ", &glft), ("EURUSD Skewed", &custom)] {
        println!(
            "{label} -> Fills: {} | End inv: {} lots | PnL: {:+.4}",
            run.results.fill_count,
            run.results.final_inventory_lots,
            run.results.net_pnl_cash
        );
    }
    Ok(())
}
