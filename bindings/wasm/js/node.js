// Node.js entry point: initializes `stratyx_bg.wasm` synchronously on import so no `await init()` is required.
import { spawn } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import init, { initSync } from './stratyx.js';
import { configureDefaultShow, installFacade } from './shared.js';

initSync({ module: readFileSync(new URL('./stratyx_bg.wasm', import.meta.url)) });
installFacade();

configureDefaultShow((html) => {
  const path = join(tmpdir(), `stratyx-report-${Date.now()}.html`);
  writeFileSync(path, html);
  if (process.env.STRATYX_NO_BROWSER) {
    return path;
  }
  const cmd =
    process.platform === 'darwin'
      ? ['open', path]
      : process.platform === 'win32'
        ? ['cmd', '/c', 'start', '', path]
        : ['xdg-open', path];
  const child = spawn(cmd[0], cmd.slice(1), { detached: true, stdio: 'ignore' });
  child.on('error', () => {});
  child.unref();
  return path;
});

export default init;
export * from './stratyx.js';
export {
  AccountType,
  Covariance,
  ExecMethod,
  Execution,
  ExecutionModel,
  MlModelSpec,
  Optimizer,
  OrderMandate,
  QueueModel,
  Resolution,
  RiskLimits,
  RiskPolicy,
  Runner,
  Strategy,
  Tca,
  calibrateSviSmile,
  datasets,
  fitHawkes,
  fitJohansen,
  portfolioRiskMetrics,
  runMftBarsBacktest,
  setShowHandler,
  simulateConcentratedAmm,
  solveBasketExecution,
  strategyTemplates,
} from './shared.js';
