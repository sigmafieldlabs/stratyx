import init, {
  ExecMethod,
  Execution,
  ExecutionModel,
  Feed,
  MlModelSpec,
  OrderMandate,
  Resolution,
  RiskPolicy,
  Runner,
  Strategy,
  Tca,
  Universe,
  almgrenChrissSchedule,
  americanOptionBaw,
  calibrateSviSmile,
  datasets,
  fitHawkes,
  fitJohansen,
  portfolioRiskMetrics,
  renderTearsheet,
  setShowHandler,
  simulateConcentratedAmm,
  strategyTemplates,
  version,
} from '../pkg/index.js';
import type { BarStepContext, BboSnapshot, ReplayContext } from '../pkg/index.js';
import { StratyxWorkerClient, ValidationError } from '../pkg/client.js';
import type {
  ExecMethod as ExecMethodSpec,
  OrderMandate as OrderMandateSpec,
  RiskPolicy as RiskPolicySpec,
  StrategySpec,
} from '../pkg/types.js';

const initPromise = init({ module_or_path: new Uint8Array() });
const ver: string = version();
setShowHandler((_html: string) => {});

const feed: Feed = datasets.l3EquityFeed();
const strat: StrategySpec = Strategy.avellanedaStoikov({ quoteLots: 20 });
const risk: RiskPolicySpec = RiskPolicy.create({ maxOrderLots: 250 });
const replay = feed.replay(strat, risk);
const midPrices: Float64Array = replay.midPriceArray();

const customReplay = feed.replayCustom('TS Quoter', (ctx: ReplayContext, bbo: BboSnapshot) => {
  ctx.cancelAll();
  if (bbo.imbalance > 0 && ctx.inventoryLots < 100) {
    ctx.buyLimit(bbo.bid, 10, { postOnly: true, postOnlySlide: true });
  }
});

const mandate: OrderMandateSpec = OrderMandate.buy('AAPL', 25_000);
const methods: ExecMethodSpec[] = [ExecMethod.twap(), ExecMethod.almgrenChriss(1e-4)];
const frontier = feed.compareExecution(mandate, methods);

const universe: Universe = datasets.multiAssetUniverse();
const customSpec: StrategySpec = universe.customStrategy('TS PIT Alpha', (ctx: BarStepContext) => {
  const eps = ctx.fundamental(ctx.symbols[0], 'eps') ?? 0.0;
  return new Float64Array(ctx.nAssets).fill(eps * 0.01);
});
const bt = universe.backtestWeights(
  'TS Matrix',
  new Float64Array(universe.nPeriods() * universe.symbols().length),
  { benchmark: 'SPY' },
);
const btBench = universe.backtest(Strategy.trendCarry(), { benchmark: 'equal_weight' });
const cmp = universe.compare([
  ['TS PIT Alpha', customSpec],
  ['Kalman', Strategy.kalmanPairs()],
]);
const tca = Tca.fromFillsCsv(datasets.file('multi_venue_fills.csv'));

const sched: Float64Array = almgrenChrissSchedule(10_000, 600, 6, 0.02, 2e-5, 1e-4);
const optPx: number = americanOptionBaw(false, 100, 105, 0.5, 0.24, 0.04, 0.0);
const smile: Float64Array = calibrateSviSmile(10000, 0.25, [[9500, 0.22]], [10000]);
const joh = fitJohansen(10, 2, new Float64Array(20), 1);
const hk = fitHawkes([0.1, 0.2, 0.3]);
const rm = portfolioRiskMetrics([0.01, -0.005, 0.008]);
const rep = renderTearsheet('{}');
const tpls = strategyTemplates();
const ammSim = simulateConcentratedAmm({ signedSwaps: [10, -25_000] });
const perpFeed: Feed = datasets.l3CryptoPerpFeed();
const scriptRun = Runner.backtest({
  initialize(ctx) {
    ctx.setExecutionModel(ExecutionModel.cash());
    ctx.addEquity('AAPL', Resolution.Daily);
  },
  onData(ctx) {
    void Execution.AlmgrenChriss;
    void MlModelSpec.walkForwardRidgeGbdt(['ofi_zscore']);
    ctx.liquidateAll();
  },
});
void tpls;
void ammSim;
void perpFeed;
void scriptRun;

async function verifyWorkerTypes(): Promise<void> {
  const client = await StratyxWorkerClient.create();
  const res = await client.backtestWeights({
    name: 'Worker TS',
    weights: new Float64Array(universe.nPeriods() * universe.symbols().length),
    transferWeights: true,
  });
  const eq: Float64Array = res.equityCurve;
  const ve = new ValidationError('bad', [{ path: 'field', message: 'invalid' }]);
  void eq;
  void ve;
  await client.terminate();
}

void initPromise;
void ver;
void midPrices;
void customReplay;
void frontier;
void bt;
void btBench;
void cmp;
void tca;
void sched;
void optPx;
void smile;
void joh;
void hk;
void rm;
void rep;
void verifyWorkerTypes;
