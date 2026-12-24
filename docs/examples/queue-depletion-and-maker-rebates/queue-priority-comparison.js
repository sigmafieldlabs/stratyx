import { ExecutionModel, QueueModel, Resolution, Runner } from "stratyx";

function runQueue(model) {
  let sym;
  return Runner.backtest(
    {
      initialize(ctx) {
        ctx.setStartDate(2024, 1, 1);
        ctx.setEndDate(2024, 6, 30);
        ctx.setCash(250000.0);
        ctx.setExecutionModel(
          ExecutionModel.crossMargin(3.0)
            .feesBps(-0.25, 1.5)
            .setQueueModel(model),
        );
        sym = ctx.addEquity("AAPL", Resolution.Daily, "sim");
      },
      onData(ctx, data) {
        const bbo = data.bbo(sym);
        ctx.quoteTwoSided(sym, bbo.bid, bbo.ask, 25, true);
      },
    },
    { name: "QueueQuoter" },
  );
}

const fifo = runQueue(QueueModel.ExactL3Fifo);
const tail = runQueue(QueueModel.PessimisticTail);
for (const [label, run] of [
  ["ExactL3Fifo", fifo],
  ["PessimisticTail", tail],
]) {
  const res = JSON.parse(run.resultsJson());
  const rebate = (-res.totalFeesCash).toFixed(2);
  console.log(
    `${label}: ${res.fills.length} fills` +
      ` | Rebates: $${rebate}` +
      ` | Final: $${run.finalEquity().toFixed(2)}`,
  );
}
