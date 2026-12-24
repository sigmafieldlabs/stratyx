use stratyx::prelude::*;
use stratyx::script::{
    DataSlice, Execution, MlModelHandle, MlModelSpec, Resolution, Runner,
    SetupContext, StrategyScript, SymbolHandle, TradeContext,
};

#[derive(Default)]
struct PurgedMicroMl {
    sym: SymbolHandle,
    ml: MlModelHandle,
}

impl StrategyScript for PurgedMicroMl {
    fn initialize(&mut self, ctx: &mut SetupContext) {
        ctx.set_start_date(2025, 1, 2);
        ctx.set_end_date(2025, 5, 30);
        ctx.set_cash(250_000.0);
        self.sym = ctx.add_equity("AAPL", Resolution::Hour, "NASDAQ");
        self.ml = ctx.add_ml_model(
            self.sym,
            MlModelSpec::walk_forward_ridge_gbdt(&[
                "ofi_zscore",
                "vpin_50",
                "microprice_skew_bps",
                "frac_diff_close",
            ])
            .target_horizon_bars(6)
            .train_window_bars(80)
            .retrain_every_bars(20)
            .purge_embargo_bars(8),
        );
    }

    fn on_data(&mut self, ctx: &mut TradeContext<'_>, data: &DataSlice) {
        if !self.ml.is_ready() || self.ml.confidence() < 0.60 {
            return;
        }
        let pred = self.ml.predict_bps(data);
        let cost = ctx.estimated_round_trip_cost_bps(self.sym);
        if pred > 1.25 * cost {
            ctx.set_holdings(self.sym, 0.75, Execution::AlmgrenChriss);
        } else if pred < -1.25 * cost {
            ctx.set_holdings(self.sym, -0.75, Execution::AlmgrenChriss);
        }
    }
}

fn main() -> Result<()> {
    let run = Runner::backtest(PurgedMicroMl::default())?;
    println!("{run}");
    run.show()?;
    println!(
        "final_equity=${:.2} | max_dd={:.2}%",
        run.results.final_equity, run.results.max_drawdown_pct
    );
    Ok(())
}
