import { Feed, Strategy } from "stratyx";

const l3Csv = `ts_ns,action,symbol,order_id,side,price,qty
1792071000000000000,add,MSFT,1,Buy,415.00,100
1792071000005000000,add,MSFT,2,Sell,415.04,100
1792071000020000000,add,MSFT,3,Buy,414.99,120
1792071000025000000,add,MSFT,4,Sell,415.05,120
1792071000060000000,execute,MSFT,1,Sell,415.00,130
1792071000090000000,add,MSFT,5,Buy,415.00,90
1792071000130000000,execute,MSFT,2,Buy,415.04,130
1792071000160000000,execute,MSFT,5,Sell,415.00,110
`;

const barsCsv = `symbol,open_ns,close_ns,open,high,low,close,volume
MSFT,1000,2000,415.00,415.40,414.90,415.20,18500
MSFT,2000,3000,415.20,415.60,415.10,415.50,21200
`;

const l3Feed = Feed.fromL3Csv(l3Csv, 100.0);
const barFeed = Feed.fromBarsCsv(barsCsv, 100.0);
const run = l3Feed.replay(
  Strategy.avellanedaStoikov({ quoteLots: 10, volatilityTicks: 0.5 }),
);

console.log(`Custom L3: ${l3Feed.symbol()} | ${l3Feed.eventCount()} events`);
console.log(
  `Replay fills: ${run.fillCount()} | Net PnL: $${run.netPnlCash().toFixed(2)}`,
);
console.log(`Custom bar feed symbol: ${barFeed.symbol()}`);
