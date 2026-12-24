from stratyx import (
    Execution,
    MlModelSpec,
    Resolution,
    Runner,
    Strategy,
)


class FracDiffSignal(Strategy):
    def initialize(self, ctx):
        ctx.set_start_date(2025, 1, 2)
        ctx.set_end_date(2025, 4, 30)
        ctx.set_cash(250_000.0)
        self.sym = ctx.add_equity("NVDA", Resolution.Hour, "NASDAQ")
        self.vol = ctx.rolling_vol(self.sym, 20)
        self.ml = ctx.add_ml_model(
            self.sym,
            MlModelSpec.walk_forward_ridge_gbdt(
                ["frac_diff_close", "ofi_zscore"],
                target_horizon_bars=4,
                train_window_bars=60,
                retrain_every_bars=15,
                purge_embargo_bars=4,
            ),
        )

    def on_data(self, ctx, data):
        if not (self.ml.is_ready and self.vol.is_ready):
            return
        pred = self.ml.predict_bps(data)
        cost = ctx.estimated_round_trip_cost_bps(self.sym)
        scale = min(0.85, 0.20 / max(self.vol.value, 0.10))
        if pred > 1.5 * cost:
            ctx.set_holdings(
                self.sym, scale, Execution.AlmgrenChriss
            )
        elif pred < -1.5 * cost:
            ctx.set_holdings(
                self.sym, -scale, Execution.AlmgrenChriss
            )


run = Runner.backtest(FracDiffSignal())
print(run)
run.show()
print(
    f"return={run.total_return_pct:.2f}% "
    f"| sharpe={run.sharpe_ratio:.2f}"
)
