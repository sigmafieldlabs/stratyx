use stratyx::prelude::*;
use stratyx::script::{
    DataSlice, Execution, MlModelHandle, MlModelSpec, Resolution, RollingVol,
    Runner, SetupContext, StrategyScript, SymbolHandle, TradeContext,
};

#[derive(Default)]
struct FracDiffSignal {
    sym: SymbolHandle,
    vol: RollingVol,
    ml: MlModelHandle,
}

impl StrategyScript for FracDiffSignal {
    fn initialize(&mut self, ctx: &mut SetupContext) {
        ctx.set_start_date(2025, 1, 2);
        ctx.set_end_date(2025, 4, 30);
        ctx.set_cash(250_000.0);
        self.sym = ctx.add_equity("NVDA", Resolution::Hour, "NASDAQ");
        self.vol = ctx.rolling_vol(self.sym, 20);
        self.ml = ctx.add_ml_model(
            self.sym,
            MlModelSpec::walk_forward_ridge_gbdt(&[
                "frac_diff_close",
                "ofi_zscore",
            ])
            .target_horizon_bars(4)
            .train_window_bars(60)
            .retrain_every_bars(15)
            .purge_embargo_bars(4),
        );
    }

    fn on_data(&mut self, ctx: &mut TradeContext<'_>, data: &DataSlice) {
        if !(self.ml.is_ready() && self.vol.is_ready()) {
            return;
        }
        let pred = self.ml.predict_bps(data);
        let cost = ctx.estimated_round_trip_cost_bps(self.sym);
        let scale = (0.20 / self.vol.value().max(0.10)).min(0.85);
        if pred > 1.5 * cost {
            ctx.set_holdings(self.sym, scale, Execution::AlmgrenChriss);
        } else if pred < -1.5 * cost {
            ctx.set_holdings(self.sym, -scale, Execution::AlmgrenChriss);
        }
    }
}

fn main() -> Result<()> {
    let run = Runner::backtest(FracDiffSignal::default())?;
    println!("{run}");
    run.show()?;
    println!(
        "return={:.2}% | sharpe={:.2}",
        run.results.total_return_pct, run.results.sharpe_ratio
    );
    Ok(())
}
