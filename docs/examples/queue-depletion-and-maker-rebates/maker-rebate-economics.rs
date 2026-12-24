use stratyx::prelude::*;
use stratyx::script::{
    DataSlice, Ema, Execution, ExecutionModel, Resolution, Runner,
    ScriptBacktestRun, SetupContext, StrategyScript, SymbolHandle,
    TradeContext,
};

struct FeeCompare {
    style: Execution,
    sym: SymbolHandle,
    fast: Ema,
    slow: Ema,
}

impl StrategyScript for FeeCompare {
    fn initialize(&mut self, ctx: &mut SetupContext) {
        ctx.set_start_date(2024, 1, 1);
        ctx.set_end_date(2024, 12, 31);
        ctx.set_cash(250_000.0);
        ctx.set_execution_model(
            ExecutionModel::cross_margin(2.0).fees_bps(-0.30, 1.80),
        );
        self.sym = ctx.add_equity("NVDA", Resolution::Daily, "sim");
        self.fast = ctx.ema(self.sym, 6);
        self.slow = ctx.ema(self.sym, 18);
    }

    fn on_data(&mut self, ctx: &mut TradeContext<'_>, _data: &DataSlice) {
        if !self.slow.is_ready() {
            return;
        }
        let w = if self.fast.value() > self.slow.value() {
            0.6
        } else {
            -0.3
        };
        ctx.set_holdings(self.sym, w, self.style);
    }
}

fn run_style(style: Execution) -> Result<ScriptBacktestRun> {
    Runner::backtest(FeeCompare {
        style,
        sym: SymbolHandle::default(),
        fast: Ema::default(),
        slow: Ema::default(),
    })
}

fn main() -> Result<()> {
    let maker = run_style(Execution::PostOnlyPeg)?;
    let taker = run_style(Execution::Market)?;
    for (label, run) in [("PostOnlyPeg", &maker), ("MarketSweep", &taker)] {
        println!(
            "{label} -> Fees: {:+.2} | Slippage: ${:.2} | Final: ${:.2}",
            run.results.total_fees_cash,
            run.results.total_slippage_cash,
            run.results.final_equity
        );
    }
    maker.show()?;
    Ok(())
}
