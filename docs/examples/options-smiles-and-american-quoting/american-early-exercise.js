import { americanOptionBaw } from "stratyx";

for (const strike of [175.0, 185.0, 195.0]) {
  const putPx = americanOptionBaw(false, 185.0, strike, 0.5, 0.24, 0.05, 0.0);
  const call0 = americanOptionBaw(true, 185.0, strike, 0.5, 0.24, 0.05, 0.0);
  const call4 = americanOptionBaw(true, 185.0, strike, 0.5, 0.24, 0.05, 0.04);
  console.log(
    `K=$${strike.toFixed(0)} -> Put: $${putPx.toFixed(4)}` +
      ` | Call (q=0%): $${call0.toFixed(4)}` +
      ` | Call (q=4%): $${call4.toFixed(4)}`,
  );
}
