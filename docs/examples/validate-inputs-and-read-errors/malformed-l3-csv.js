import { Feed } from "stratyx";

const badCsv = `ts_ns,action,symbol,order_id,side,price,qty
not_a_timestamp,add,AAPL,101,Buy,185.00,100
1792071000005000000,add,AAPL,102,Hold,185.04,100
1792071000010000000,add,AAPL,103,Buy,-185.01,100
`;

try {
  Feed.fromL3Csv(badCsv, 100.0);
} catch (err) {
  if (err.name === "ValidationError") {
    console.log(`Collected ${err.issues.length} CSV issues:`);
    for (const issue of err.issues) {
      console.log(`  ${issue.path} -> ${issue.message}`);
    }
  }
}
