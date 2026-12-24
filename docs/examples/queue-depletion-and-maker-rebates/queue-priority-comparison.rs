use stratyx::prelude::*;
use stratyx::script::{
    DataSlice, ExecutionModel, QueueModel, Resolution, Runner,
    ScriptBacktestRun, SetupContext, StrategyScript, SymbolHandle,
    TradeContext,
};

struct QueueQuoter {
    model: QueueModel,
    sym: SymbolHandle,
}

impl StrategyScript for QueueQuoter {
    fn initialize(&mut self, ctx: &mut SetupContext) {
        ctx.set_start_date(2024, 1, 1);
        ctx.set_end_date(2024, 6, 30);
        ctx.set_cash(250_000.0);
        ctx.set_execution_model(
            ExecutionModel::cross_margin(3.0)
                .fees_bps(-0.25, 1.5)
                .queue_model(self.model),
        );
        self.sym = ctx.add_equity("AAPL", Resolution::Daily, "sim");
    }

    fn on_data(&mut self, ctx: &mut TradeContext<'_>, data: &DataSlice) {
        let bbo = data.bbo(self.sym);
        ctx.quote_two_sided(self.sym, bbo.bid, bbo.ask, 25, true);
    }
}

fn run_queue(model: QueueModel) -> Result<ScriptBacktestRun> {
    Runner::backtest(QueueQuoter {
        model,
        sym: SymbolHandle::default(),
    })
}

fn main() -> Result<()> {
    let fifo = run_queue(QueueModel::ExactL3Fifo)?;
    let tail = run_queue(QueueModel::PessimisticTail)?;
    for (label, run) in [("ExactL3Fifo", &fifo), ("PessimisticTail", &tail)] {
        let fills = run.results.fills.len();
        let rebate = -run.results.total_fees_cash;
        println!(
            "{label}: {fills} fills | Rebates: ${rebate:.2} \
             | Final: ${:.2}",
            run.results.final_equity
        );
    }
    Ok(())
}
