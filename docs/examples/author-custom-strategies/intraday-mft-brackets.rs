use std::collections::BTreeSet;
use stratyx::data::parse_bars_csv;
use stratyx::prelude::*;

#[derive(Default)]
struct BracketBreakout {
    entered: BTreeSet<SymbolId>,
}

impl EngineStrategy for BracketBreakout {
    fn on_bar<C: StrategyContext>(&mut self, ctx: &mut C, bar: &Bar) {
        if self.entered.insert(bar.symbol) {
            let close = (bar.close.0 as f64) / 100.0;
            let tp = ((close * 1.01) * 100.0).round() as i64;
            let sl = ((close * 0.985) * 100.0).round() as i64;
            ctx.submit_command(OrderCommand::SubmitBracket {
                venue: VenueId(1),
                symbol: bar.symbol,
                entry_side: Side::Buy,
                entry_limit_price: None,
                take_profit_price: PriceTicks(tp),
                stop_loss_price: PriceTicks(sl),
                qty: LotQty(100),
            });
        }
    }
}

fn main() -> Result<()> {
    let bars_csv = concat!(
        "symbol,open_ns,close_ns,open,high,low,close,volume\n",
        "AAPL,1700000000000000000,1700000300000000000,",
        "185.00,185.40,184.80,185.10,50000\n",
        "NVDA,1700000000000000000,1700000300000000000,",
        "120.00,120.50,119.70,120.10,80000\n",
        "AAPL,1700000300000000000,1700000600000000000,",
        "185.15,187.40,185.05,187.10,62000\n",
        "NVDA,1700000300000000000,1700000600000000000,",
        "120.05,120.20,117.80,118.10,95000\n",
        "AAPL,1700000600000000000,1700000900000000000,",
        "187.10,187.60,186.90,187.40,54000\n",
        "NVDA,1700000600000000000,1700000900000000000,",
        "118.10,118.60,117.90,118.40,70000\n",
    );
    let bars = parse_bars_csv(bars_csv, 100.0)?;
    let cfg = MftSimulationConfig {
        initial_cash: 100_000.0,
        ..MftSimulationConfig::default()
    };
    let sim = MultiAssetEventSimulator::new(cfg, 2)?;
    let mut strat = BracketBreakout::default();
    let res = sim.run(&mut strat, &bars, &[], &[])?;
    let end_eq = res.net_equity_curve.last().copied().unwrap_or(100_000.0);
    let aapl = res.final_positions_lots.get("AAPL").copied().unwrap_or(0);
    let nvda = res.final_positions_lots.get("NVDA").copied().unwrap_or(0);
    println!(
        "fills={} | end_equity=${end_eq:.2} | fees=${:.2}",
        res.fills.len(),
        res.total_fees_cash
    );
    println!("final_lots: AAPL={aapl} NVDA={nvda}");
    Ok(())
}
