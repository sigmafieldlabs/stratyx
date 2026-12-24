use stratyx::prelude::*;

#[derive(Default)]
struct MicropriceAudit {
    steps: u64,
    buy_tilt: u64,
    sell_tilt: u64,
    sample: String,
}

impl EngineStrategy for MicropriceAudit {
    fn on_book_top<C: StrategyContext>(
        &mut self,
        _ctx: &mut C,
        _symbol: SymbolId,
        bbo: TopOfBook,
    ) {
        self.steps += 1;
        let imb = bbo.queue_imbalance();
        if imb > 0.15 {
            self.buy_tilt += 1;
            if self.sample.is_empty() {
                let bid = (bbo.bid.price.0 as f64) / 100.0;
                let ask = (bbo.ask.price.0 as f64) / 100.0;
                let mid = bbo.mid_ticks() / 100.0;
                let micro = bbo.microprice_ticks() / 100.0;
                self.sample = format!(
                    "Bid ${bid:.2} x {} | Ask ${ask:.2} x {} \
                     | Mid ${mid:.4} | Micro ${micro:.4} | Imb {imb:+.3}",
                    bbo.bid.total_qty.0, bbo.ask.total_qty.0
                );
            }
        } else if imb < -0.15 {
            self.sell_tilt += 1;
        }
    }
}

fn main() -> Result<()> {
    let feed = datasets::l3_equity_feed()?;
    let mut audit = MicropriceAudit::default();
    let _ = feed.replay_custom("Microprice Audit", &mut audit).build()?;
    println!(
        "BBO updates: {} | Buy-tilted: {} | Sell-tilted: {}",
        audit.steps, audit.buy_tilt, audit.sell_tilt
    );
    println!("{}", audit.sample);
    Ok(())
}
