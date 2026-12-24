use stratyx::book::OrderFlags;
use stratyx::prelude::*;

#[derive(Default)]
struct RaceQuoter {
    step: u64,
}

impl EngineStrategy for RaceQuoter {
    fn on_book_top<C: StrategyContext>(
        &mut self,
        ctx: &mut C,
        symbol: SymbolId,
        bbo: TopOfBook,
    ) {
        self.step += 1;
        if self.step == 1 {
            ctx.submit_command(OrderCommand::Submit {
                venue: VenueId(1),
                symbol,
                side: Side::Buy,
                order_type: OrderType::Limit {
                    limit_price: bbo.bid.price,
                },
                qty: LotQty(25),
                tif: TimeInForce::Gtc,
                flags: OrderFlags {
                    post_only: true,
                    post_only_slide: false,
                    display_qty: None,
                },
            });
        } else if self.step == 2 {
            ctx.submit_command(OrderCommand::CancelAll {
                symbol: Some(symbol),
            });
        }
    }
}

fn run_race(signal_ns: u64) -> Result<ReplayRun> {
    let csv = format!(
        "ts_ns,action,symbol,order_id,side,price,qty\n\
         1000000,add,AAPL,1,Buy,185.00,50\n\
         1002000,add,AAPL,2,Sell,185.04,50\n\
         {signal_ns},add,AAPL,3,Sell,185.02,200\n\
         1090000,execute,AAPL,1,Sell,185.00,120\n\
         1150000,add,AAPL,4,Buy,184.92,100\n\
         1160000,add,AAPL,5,Sell,184.96,100\n"
    );
    let feed = Feed::from_l3_csv(&csv, 100.0)?;
    let mut strat = RaceQuoter::default();
    feed.replay_custom("Cancel Race", &mut strat).build()
}

fn main() -> Result<()> {
    let early = run_race(1_040_000)?;
    let late = run_race(1_070_000)?;
    println!(
        "Early cancel (1040us) -> Fills: {} | CancelRejects: {} \
         | PnL: {:+.2}",
        early.results.fill_count,
        early.results.cancel_reject_races,
        early.results.net_pnl_cash
    );
    println!(
        "Late cancel  (1070us) -> Fills: {} | CancelRejects: {} \
         | PnL: {:+.2}",
        late.results.fill_count,
        late.results.cancel_reject_races,
        late.results.net_pnl_cash
    );
    Ok(())
}
