use stratyx::prelude::*;
use stratyx::script::{
    DataSlice, Ema, Execution, ExecutionModel, Resolution, RiskLimits, Runner,
    SetupContext, StrategyScript, SymbolHandle, TradeContext,
};

struct CappedTrend {
    limits: RiskLimits,
    nvda: SymbolHandle,
    fast: Ema,
    slow: Ema,
}

impl CappedTrend {
    fn new(max_pct: f64, max_ord: i64, max_pos: i64) -> Self {
        Self {
            limits: RiskLimits::new()
                .max_position_pct(max_pct)
                .max_order_lots(max_ord)
                .max_position_lots(max_pos)
                .max_drawdown_pct(8.0)
                .price_collar_bps(150.0),
            nvda: SymbolHandle::default(),
            fast: Ema::default(),
            slow: Ema::default(),
        }
    }
}

impl StrategyScript for CappedTrend {
    fn initialize(&mut self, ctx: &mut SetupContext) {
        ctx.set_start_date(2024, 1, 1);
        ctx.set_end_date(2024, 12, 31);
        ctx.set_cash(200_000.0);
        ctx.set_execution_model(
            ExecutionModel::cross_margin(3.0)
                .fees_bps(-0.2, 1.0)
                .latency_us(50),
        );
        ctx.set_risk_limits(self.limits);
        self.nvda = ctx.add_equity("NVDA", Resolution::Daily, "nyse");
        self.fast = ctx.ema(self.nvda, 8);
        self.slow = ctx.ema(self.nvda, 21);
    }

    fn on_data(&mut self, ctx: &mut TradeContext<'_>, _data: &DataSlice) {
        if !self.slow.is_ready() {
            return;
        }
        if self.fast.value() > self.slow.value() {
            ctx.set_holdings(self.nvda, 0.90, Execution::AlmgrenChriss);
        } else {
            ctx.liquidate(self.nvda);
        }
    }
}

fn main() -> Result<()> {
    for (label, pct, ord_cap, pos_cap) in [
        ("Unconstrained", 1.00, 5_000, 25_000),
        ("Capped (25%)", 0.25, 150, 600),
    ] {
        let run = Runner::backtest(CappedTrend::new(pct, ord_cap, pos_cap))?;
        println!(
            "{label:<13} final=${:9.2} ret={:+6.2}% \
             sharpe={:4.2} max_dd={:4.2}%",
            run.results.final_equity,
            run.results.total_return_pct,
            run.results.sharpe_ratio,
            run.results.max_drawdown_pct,
        );
        if label == "Capped (25%)" {
            run.show()?;
        }
    }
    Ok(())
}
