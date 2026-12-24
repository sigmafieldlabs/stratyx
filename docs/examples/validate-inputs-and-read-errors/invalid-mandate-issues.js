import { ExecMethod, OrderMandate, datasets } from "stratyx";

const feed = datasets.l3EquityFeed();
const badMandate = OrderMandate.buy("AAPL", -500.0, {
  slices: 1,
  arrivalPrice: 0.0,
  tempImpactEta: -0.01,
});

try {
  feed.compareExecution(badMandate, [ExecMethod.twap()]);
} catch (err) {
  if (err.name === "ValidationError") {
    console.log(`Mandate rejected with ${err.issues.length} issues:`);
    for (const issue of err.issues) {
      console.log(`  ${issue.path} -> ${issue.message}`);
    }
  }
}
