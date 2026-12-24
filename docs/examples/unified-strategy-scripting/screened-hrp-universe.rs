use stratyx::prelude::*;
use stratyx::script::{
    Covariance, DataSlice, Execution, Optimizer, Resolution, Runner,
    SetupContext, StrategyScript, TradeContext,
};

#[derive(Default)]
struct ScreenedHrpUniverse;

impl StrategyScript for ScreenedHrpUniverse {
    fn initialize(&mut self, ctx: &mut SetupContext) {
        ctx.set_start_date(2024, 1, 2);
        ctx.set_end_date(2025, 12, 31);
        ctx.set_cash(1_000_000.0);
        ctx.add_universe(
            "US_EQUITIES",
            Resolution::Monthly,
            |coarse| {
                coarse
                    .iter()
                    .filter(|c| c.has_fundamentals && c.price > 100.0)
                    .map(|c| c.symbol.clone())
                    .collect()
            },
            |fine| {
                fine.iter()
                    .filter(|f| f.roe >= 0.25 && f.eps_growth_yoy >= 0.18)
                    .map(|f| f.symbol.clone())
                    .collect()
            },
        );
    }

    fn on_data(&mut self, ctx: &mut TradeContext<'_>, data: &DataSlice) {
        if !data.is_universe_rebalance_day() || data.step_index() < 21 {
            return;
        }
        let targets = ctx.optimize_portfolio(
            data.active_universe(),
            Optimizer::Hrp,
            Covariance::Denoised,
            42,
        );
        ctx.set_portfolio_targets(&targets, Execution::Vwap);
    }
}

fn main() -> Result<()> {
    let run = Runner::backtest(ScreenedHrpUniverse)?;
    println!("{run}");
    run.show()?;
    println!(
        "final_equity=${:.2} | max_dd={:.2}%",
        run.results.final_equity, run.results.max_drawdown_pct
    );
    Ok(())
}
