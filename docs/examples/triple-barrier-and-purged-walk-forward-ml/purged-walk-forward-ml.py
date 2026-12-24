from stratyx import (
    Execution,
    MlModelSpec,
    Resolution,
    Runner,
    Strategy,
)


class PurgedMicroMl(Strategy):
    def initialize(self, ctx):
        ctx.set_start_date(2025, 1, 2)
        ctx.set_end_date(2025, 5, 30)
        ctx.set_cash(250_000.0)
        self.sym = ctx.add_equity("AAPL", Resolution.Hour, "NASDAQ")
        self.ml = ctx.add_ml_model(
            self.sym,
            MlModelSpec.walk_forward_ridge_gbdt(
                [
                    "ofi_zscore",
                    "vpin_50",
                    "microprice_skew_bps",
                    "frac_diff_close",
                ],
                target_horizon_bars=6,
                train_window_bars=80,
                retrain_every_bars=20,
                purge_embargo_bars=8,
            ),
        )

    def on_data(self, ctx, data):
        if not self.ml.is_ready or self.ml.confidence < 0.60:
            return
        pred = self.ml.predict_bps(data)
        cost = ctx.estimated_round_trip_cost_bps(self.sym)
        if pred > 1.25 * cost:
            ctx.set_holdings(
                self.sym, 0.75, Execution.AlmgrenChriss
            )
        elif pred < -1.25 * cost:
            ctx.set_holdings(
                self.sym, -0.75, Execution.AlmgrenChriss
            )


run = Runner.backtest(PurgedMicroMl())
print(run)
run.show()
print(
    f"final_equity=${run.final_equity:.2f} "
    f"| max_dd={run.max_drawdown_pct:.2f}%"
)
