import { fitHawkes } from "stratyx";

const offsetsSec = [0.0, 0.0078125, 0.015625, 0.03125];
const tsSec = [];
for (let c = 0; c < 32; c += 1) {
  for (const off of offsetsSec) {
    tsSec.push(c * 1.0 + off);
  }
}

const fit = fitHawkes(tsSec);
console.log(
  `baseline_mu=${fit.mu.toFixed(4)} ` +
    `| excitation_alpha=${fit.alpha.toFixed(4)}`,
);
console.log(
  `decay_beta=${fit.beta.toFixed(4)} ` +
    `| branching_ratio=${fit.branching_ratio.toFixed(4)}`,
);
console.log(`log_likelihood=${fit.log_likelihood.toFixed(2)}`);
