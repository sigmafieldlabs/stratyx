use stratyx::prelude::*;
use stratyx::script::{
    Bollinger, DataSlice, Ema, Execution, KalmanSpread, Resolution, Rsi,
    Runner, SetupContext, StrategyScript, SymbolHandle, TradeContext,
};

#[derive(Default)]
struct MultiIndicatorScript {
    aapl: SymbolHandle,
    msft: SymbolHandle,
    ema: Ema,
    rsi: Rsi,
    boll: Bollinger,
    kalman: KalmanSpread,
}

impl StrategyScript for MultiIndicatorScript {
    fn initialize(&mut self, ctx: &mut SetupContext) {
        ctx.set_start_date(2024, 1, 2);
        ctx.set_end_date(2025, 12, 31);
        ctx.set_cash(500_000.0);
        self.aapl = ctx.add_equity("AAPL", Resolution::Daily, "NASDAQ");
        self.msft = ctx.add_equity("MSFT", Resolution::Daily, "NASDAQ");
        self.ema = ctx.ema(self.aapl, 20);
        self.rsi = ctx.rsi(self.aapl, 14);
        self.boll = ctx.bollinger(self.aapl, 20, 2.0);
        self.kalman = ctx.kalman_spread(self.aapl, self.msft);
    }

    fn on_data(&mut self, ctx: &mut TradeContext<'_>, data: &DataSlice) {
        if !(self.boll.is_ready() && self.kalman.is_ready()) {
            return;
        }
        let px = data.close(self.aapl);
        let mut trend = if px > self.ema.value() { 0.25 } else { -0.10 };
        if self.rsi.value() > 72.0 || self.boll.percent_b() > 0.95 {
            trend = 0.0;
        }
        let z = self.kalman.z_score();
        let pair_w = if z > 1.2 {
            -0.30
        } else if z < -1.2 {
            0.30
        } else {
            0.0
        };
        ctx.set_holdings(self.aapl, trend + pair_w, Execution::AlmgrenChriss);
        ctx.set_holdings(self.msft, 0.25 - pair_w, Execution::AlmgrenChriss);
    }
}

fn main() -> Result<()> {
    let run = Runner::backtest(MultiIndicatorScript::default())?;
    println!("{run}");
    run.show()?;
    println!(
        "final_equity=${:.2} | sharpe={:.2}",
        run.results.final_equity, run.results.sharpe_ratio
    );
    Ok(())
}
