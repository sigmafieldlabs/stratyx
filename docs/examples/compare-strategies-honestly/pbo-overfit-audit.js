import { Strategy, datasets } from "stratyx";

const univ = datasets.ratesCreditRvUniverse();
const grid = [3, 5, 8, 12, 18, 25].map((lb) => [
  `Sweep ${lb}d`,
  Strategy.trendCarry({ lookbackBars: lb }),
]);

const cmp = univ.compare(grid);
console.log(cmp.text());
cmp.show();

const cscv = JSON.parse(cmp.cscvJson());
const pbo = (cscv.pbo * 100.0).toFixed(1);
const rnk = cscv.mean_oos_relative_rank.toFixed(3);
console.log(
  `pbo=${pbo}% | oos_rank=${rnk} | splits=${cscv.combinations_evaluated}`,
);
