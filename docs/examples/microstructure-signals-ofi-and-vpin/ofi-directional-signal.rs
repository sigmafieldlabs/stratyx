use stratyx::prelude::*;
use stratyx::script::{
    DataSlice, Execution, ExecutionModel, Ofi, Resolution, Runner,
    SetupContext, StrategyScript, SymbolHandle, TradeContext, Vpin,
};

#[derive(Default)]
struct OfiDirectional {
    sym: SymbolHandle,
    ofi: Ofi,
    vpin: Vpin,
}

impl StrategyScript for OfiDirectional {
    fn initialize(&mut self, ctx: &mut SetupContext) {
        ctx.set_start_date(2025, 1, 2);
        ctx.set_end_date(2025, 4, 30);
        ctx.set_cash(250_000.0);
        ctx.set_execution_model(
            ExecutionModel::portfolio_margin().fees_bps(-0.2, 1.0),
        );
        self.sym = ctx.add_equity("AAPL", Resolution::Hour, "NASDAQ");
        self.ofi = ctx.ofi(self.sym, 16);
        self.vpin = ctx.vpin(self.sym, 20);
    }

    fn on_data(&mut self, ctx: &mut TradeContext<'_>, data: &DataSlice) {
        if !(self.ofi.is_ready() && self.vpin.is_ready()) {
            return;
        }
        if self.vpin.value() > 0.55 {
            ctx.liquidate(self.sym);
            return;
        }
        let bbo = data.bbo(self.sym);
        let skew = ((bbo.microprice - bbo.mid) / bbo.mid) * 10_000.0;
        if self.ofi.value() > 0.8 && skew > 0.02 {
            ctx.set_holdings(self.sym, 0.80, Execution::Twap);
        } else if self.ofi.value() < -0.8 && skew < -0.02 {
            ctx.set_holdings(self.sym, -0.80, Execution::Twap);
        }
    }
}

fn main() -> Result<()> {
    let run = Runner::backtest(OfiDirectional::default())?;
    println!("{run}");
    run.show()?;
    println!(
        "equity=${:.2} | sharpe={:.2}",
        run.results.final_equity, run.results.sharpe_ratio
    );
    Ok(())
}
