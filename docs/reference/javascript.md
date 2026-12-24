# JavaScript and TypeScript API reference

Generated from the npm package's TypeScript declarations and their JSDoc. Overloads
remain together, and the declaration text is that of this release; do not edit by hand.

## stratyx

<a id="stratyx-validationissue"></a>

### ValidationIssue

No additional description in the package source.

```typescript
export interface ValidationIssue {
  readonly path: string;
  readonly message: string;
}
```

<a id="stratyx-bbosnapshot"></a>

### BboSnapshot

No additional description in the package source.

```typescript
export interface BboSnapshot {
  readonly bid: number;
  readonly ask: number;
  readonly mid: number;
  readonly microprice: number;
  readonly bidTicks: number;
  readonly askTicks: number;
  readonly spreadTicks: number;
  readonly bidQty: number;
  readonly askQty: number;
  readonly imbalance: number;
  readonly timestampNs: number;
}
```

<a id="stratyx-limitorderoptions"></a>

### LimitOrderOptions

No additional description in the package source.

```typescript
export interface LimitOrderOptions {
  readonly postOnly?: boolean;
  readonly postOnlySlide?: boolean;
  readonly ioc?: boolean;
}
```

<a id="stratyx-replaycontext"></a>

### ReplayContext

No additional description in the package source.

```typescript
export interface ReplayContext {
  readonly inventoryLots: number;
  readonly nowNs: number;
  buyLimit(price: number, qty: number, opts?: LimitOrderOptions): void;
  sellLimit(price: number, qty: number, opts?: LimitOrderOptions): void;
  buyMarket(qty: number): void;
  sellMarket(qty: number): void;
  cancel(clientOrderId: number): void;
  cancelAll(): void;
}
```

<a id="stratyx-customreplayhandler"></a>

### CustomReplayHandler

No additional description in the package source.

```typescript
export type CustomReplayHandler =
  | ((ctx: ReplayContext, bbo: BboSnapshot) => void)
  | {
      onBookTop(ctx: ReplayContext, bbo: BboSnapshot): void;
```

<a id="stratyx-barstepcontext"></a>

### BarStepContext

No additional description in the package source.

```typescript
export interface BarStepContext {
  readonly periodIndex: number;
  readonly nAssets: number;
  readonly symbols: readonly string[];
  readonly timestampNs: number;
  readonly closePrices: Float64Array;
  readonly priceHistory: Float64Array;
  readonly returnHistory: Float64Array;
  fundamental(symbol: string, metric: string): number | undefined;
}
```

<a id="stratyx-backtestoptions"></a>

### BacktestOptions

No additional description in the package source.

```typescript
export interface BacktestOptions {
  readonly initialEquity?: number;
  readonly periodsPerYear?: number;
  readonly benchmark?: string;
  readonly benchmarkReturns?: {
    readonly name: string;
    readonly returns: Float64Array | readonly number[];
  };
}
```

<a id="stratyx-report"></a>

### Report

No additional description in the package source.

```typescript
export declare class Report {
  private constructor();
  readonly title: string;
  readonly subtitle: string;
  text(): string;
  toText(): string;
  toString(): string;
  html(): string;
  toHtml(): string;
  toJson(): string;
  show(element?: unknown): boolean | string;
  free(): void;
  [Symbol.dispose](): void;
}
```

<a id="stratyx-replayrun"></a>

### ReplayRun

No additional description in the package source.

```typescript
export declare class ReplayRun {
  private constructor();
  netPnlCash(): number;
  fillCount(): number;
  makerFillRatio(): number;
  finalInventoryLots(): number;
  cancelRejectRaces(): number;
  midPriceArray(): Float64Array;
  inventoryArray(): Float64Array;
  resultsJson(): string;
  report(): Report;
  text(): string;
  toText(): string;
  toString(): string;
  toHtml(): string;
  show(element?: unknown): boolean | string;
  free(): void;
  [Symbol.dispose](): void;
}
```

<a id="stratyx-executioncomparison"></a>

### ExecutionComparison

No additional description in the package source.

```typescript
export declare class ExecutionComparison {
  private constructor();
  trajectoryCount(): number;
  trajectoryInventoryArray(index: number): Float64Array;
  trajectoriesJson(): string;
  report(): Report;
  text(): string;
  toText(): string;
  toString(): string;
  toHtml(): string;
  show(element?: unknown): boolean | string;
  free(): void;
  [Symbol.dispose](): void;
}
```

<a id="stratyx-basketexecutionrun"></a>

### BasketExecutionRun

No additional description in the package source.

```typescript
export declare class BasketExecutionRun {
  private constructor();
  nAssets(): number;
  steps(): number;
  expectedImpactCost(): number;
  executionVariance(): number;
  inventoryMatrixArray(): Float64Array;
  tradeListMatrixArray(): Float64Array;
  report(): Report;
  text(): string;
  toText(): string;
  toString(): string;
  toHtml(): string;
  show(element?: unknown): boolean | string;
  free(): void;
  [Symbol.dispose](): void;
}
```

<a id="stratyx-feed"></a>

### Feed

No additional description in the package source.

```typescript
export declare class Feed {
  private constructor();
  static fromL3Csv(csvText: string, priceScale?: number): Feed;
  static fromBarsCsv(csvText: string, priceScale?: number): Feed;
  static fromDbnBytes(symbol: string, rawBytes: Uint8Array, tick1e9: number): Feed;
  static fromFramedDbn(fallbackSymbol: string, rawBytes: Uint8Array, tick1e9: number): Feed;
  static datasetL3Equity(): Feed;
  static datasetL3CryptoPerp(): Feed;
  static datasetL3FxSpot(): Feed;
  symbol(): string;
  eventCount(): number;
  resample(barSpec: Record<string, unknown> | string): Array<Record<string, unknown>>;
  resampleJson(barSpecJson: string): string;
  replay(
    strategy: StrategySpec | Record<string, unknown> | string,
    risk?: RiskPolicySpec | Record<string, unknown> | string,
  ): ReplayRun;
  replayCustom(
    name: string,
    handler: CustomReplayHandler,
    risk?: RiskPolicySpec | Record<string, unknown> | string,
  ): ReplayRun;
  compareExecution(
    mandate: OrderMandateSpec | Record<string, unknown> | string,
    methods: Array<ExecMethodSpec | Record<string, unknown>> | string,
  ): ExecutionComparison;
  free(): void;
  [Symbol.dispose](): void;
}
```

<a id="stratyx-backtestrun"></a>

### BacktestRun

No additional description in the package source.

```typescript
export declare class BacktestRun {
  private constructor();
  annualizedSharpe(): number;
  probabilisticSharpeProb(): number;
  maxDrawdownPct(): number;
  finalEquity(): number;
  totalCostCash(): number;
  equityCurveArray(): Float64Array;
  netReturnsArray(): Float64Array;
  resultsJson(): string;
  report(): Report;
  text(): string;
  toText(): string;
  toString(): string;
  toHtml(): string;
  show(element?: unknown): boolean | string;
  free(): void;
  [Symbol.dispose](): void;
}
```

<a id="stratyx-strategycomparison"></a>

### StrategyComparison

No additional description in the package source.

```typescript
export declare class StrategyComparison {
  private constructor();
  pbo(): number;
  candidatesJson(): string;
  cscvJson(): string;
  report(): Report;
  text(): string;
  toText(): string;
  toString(): string;
  toHtml(): string;
  show(element?: unknown): boolean | string;
  free(): void;
  [Symbol.dispose](): void;
}
```

<a id="stratyx-walkforwardrun"></a>

### WalkForwardRun

No additional description in the package source.

```typescript
export declare class WalkForwardRun {
  private constructor();
  oosSharpe(): number;
  meanIsSharpe(): number;
  sharpeRetentionRatio(): number;
  oosEquityCurveArray(): Float64Array;
  foldsJson(): string;
  report(): Report;
  text(): string;
  toText(): string;
  toString(): string;
  toHtml(): string;
  show(element?: unknown): boolean | string;
  free(): void;
  [Symbol.dispose](): void;
}
```

<a id="stratyx-universe"></a>

### Universe

No additional description in the package source.

```typescript
export declare class Universe {
  private constructor();
  static fromBarsCsv(
    barsCsv: string,
    priceScale?: number,
    fundamentalsCsv?: string,
    benchmarkBarsCsv?: string,
  ): Universe;
  static datasetMultiAsset(): Universe;
  static datasetMacroFutures(): Universe;
  static datasetRatesCreditRv(): Universe;
  symbols(): string[];
  symbolsJson(): string;
  benchmarkNames(): string[];
  benchmarkNamesJson(): string;
  nPeriods(): number;
  closePricesArray(): Float64Array;
  periodReturnsArray(): Float64Array;
  closeTimestampsArray(): Float64Array;
  fundamentalAsOf(symbol: string, metric: string, asOfNs: number): number | undefined;
  backtest(
    strategy: StrategySpec | Record<string, unknown> | string,
    options?: number | BacktestOptions,
  ): BacktestRun;
  backtestWeights(
    name: string,
    weights: Float64Array | number[] | number[][],
    options?: number | BacktestOptions,
  ): BacktestRun;
  customStrategy(
    name: string,
    stepFn: (ctx: BarStepContext) => Float64Array | number[],
  ): StrategySpec;
  backtestCustom(
    name: string,
    stepFn: (ctx: BarStepContext) => Float64Array | number[],
    options?: number | BacktestOptions,
  ): BacktestRun;
  compare(
    candidates: Array<[string, StrategySpec | Record<string, unknown>]> | string,
  ): StrategyComparison;
  walkForward(
    mode: Record<string, unknown> | string,
    candidates: Array<[string, StrategySpec | Record<string, unknown>]> | string,
  ): WalkForwardRun;
  free(): void;
  [Symbol.dispose](): void;
}
```

<a id="stratyx-tcarun"></a>

### TcaRun

No additional description in the package source.

```typescript
export declare class TcaRun {
  private constructor();
  totalShortfallBps(): number;
  totalShortfallCash(): number;
  shortfallJson(): string;
  venueScorecardsJson(): string;
  report(): Report;
  text(): string;
  toText(): string;
  toString(): string;
  toHtml(): string;
  show(element?: unknown): boolean | string;
  free(): void;
  [Symbol.dispose](): void;
}
```

<a id="stratyx-scriptbacktestrun"></a>

### ScriptBacktestRun

No additional description in the package source.

```typescript
export declare class ScriptBacktestRun {
  private constructor();
  finalEquity(): number;
  totalReturnPct(): number;
  sharpeRatio(): number;
  maxDrawdownPct(): number;
  equityCurveArray(): Float64Array;
  resultsJson(): string;
  report(): Report;
  text(): string;
  toText(): string;
  toString(): string;
  toHtml(): string;
  show(element?: unknown): boolean | string;
  free(): void;
  [Symbol.dispose](): void;
}
```

<a id="stratyx-datasets"></a>

### datasets

No additional description in the package source.

```typescript
export declare const datasets: {
  file(
    name:
      | 'aapl_l3.csv'
      | 'multi_venue_fills.csv'
      | 'multi_asset_bars.csv'
      | 'pit_fundamentals.csv'
      | string,
  ): string;
```

<a id="stratyx-strategy"></a>

### Strategy

No additional description in the package source.

```typescript
export declare const Strategy: {
  avellanedaStoikov(options?: Record<string, unknown>): StrategySpec;
```

<a id="stratyx-execmethod"></a>

### ExecMethod

No additional description in the package source.

```typescript
export declare const ExecMethod: {
  twap(): ExecMethodSpec;
```

<a id="stratyx-riskpolicy"></a>

### RiskPolicy

No additional description in the package source.

```typescript
export declare const RiskPolicy: {
  institutionalDefault(overrides?: Partial<RiskPolicySpec> & Record<string, unknown>): RiskPolicySpec;
```

<a id="stratyx-ordermandate"></a>

### OrderMandate

No additional description in the package source.

```typescript
export declare const OrderMandate: {
  create(
    symbol: string,
    side: 'Buy' | 'Sell',
    totalQty: number,
    options?: Record<string, unknown>,
  ): OrderMandateSpec;
```

<a id="stratyx-tca"></a>

### Tca

No additional description in the package source.

```typescript
export declare const Tca: {
  fromFillsCsv(csvText: string): TcaRun;
```

<a id="stratyx-setshowhandler"></a>

### setShowHandler

No additional description in the package source.

```typescript
export declare function setShowHandler(
  handler?: ((html: string, element?: unknown) => void) | null,
): void;
```

<a id="stratyx-solvebasketexecution"></a>

### solveBasketExecution

No additional description in the package source.

```typescript
export declare function solveBasketExecution(
  symbols: string[] | string,
  spec: Record<string, unknown> | string,
): BasketExecutionRun;
```

<a id="stratyx-fitjohansen"></a>

### fitJohansen

No additional description in the package source.

```typescript
export declare function fitJohansen(
  nPeriods: number,
  nAssets: number,
  series: Float64Array | number[],
  arDiffLags?: number,
): Record<string, unknown>;
```

<a id="stratyx-fithawkes"></a>

### fitHawkes

No additional description in the package source.

```typescript
export declare function fitHawkes(timestampsSec: Float64Array | number[]): Record<string, unknown>;
```

<a id="stratyx-calibratesvismile"></a>

### calibrateSviSmile

No additional description in the package source.

```typescript
export declare function calibrateSviSmile(
  forwardTicks: number,
  timeToExpiryYears: number,
  strikeVolQuotes: Array<[number, number]> | string,
  evalStrikes: Float64Array | number[],
): Float64Array;
```

<a id="stratyx-portfolioriskmetrics"></a>

### portfolioRiskMetrics

No additional description in the package source.

```typescript
export declare function portfolioRiskMetrics(
  returns: Float64Array | number[],
  periodsPerYear?: number,
  riskFreePerPeriod?: number,
): Record<string, unknown>;
```

<a id="stratyx-strategytemplates"></a>

### strategyTemplates

No additional description in the package source.

```typescript
export declare function strategyTemplates(): Array<Record<string, unknown>>;
```

<a id="stratyx-simulateconcentratedamm"></a>

### simulateConcentratedAmm

No additional description in the package source.

```typescript
export declare function simulateConcentratedAmm(options: {
  initialSpot?: number;
```

<a id="stratyx-runmftbarsbacktest"></a>

### runMftBarsBacktest

No additional description in the package source.

```typescript
export declare function runMftBarsBacktest(
  barsCsv: string,
  handler:
    | ((ctx: Record<string, unknown>, bar: Record<string, unknown>) => void)
    | { onBar(ctx: Record<string, unknown>, bar: Record<string, unknown>): void },
  options?: { initialCash?: number; priceScale?: number },
): Record<string, unknown>;
```

<a id="stratyx-symbolhandle"></a>

### SymbolHandle

No additional description in the package source.

```typescript
export interface SymbolHandle {
  readonly idx: number;
  readonly symbol: string;
}
```

<a id="stratyx-resolution"></a>

### Resolution

No additional description in the package source.

```typescript
export declare const Resolution: {
  readonly TickL3: { readonly kind: string; readonly param: number };
```

<a id="stratyx-queuemodel"></a>

### QueueModel

No additional description in the package source.

```typescript
export declare const QueueModel: {
  readonly ExactL3Fifo: 'ExactL3Fifo';
```

<a id="stratyx-accounttype"></a>

### AccountType

No additional description in the package source.

```typescript
export declare const AccountType: {
  readonly Cash: { readonly kind: string; readonly maxLeverage: number };
```

<a id="stratyx-executionmodel"></a>

### ExecutionModel

No additional description in the package source.

```typescript
export declare class ExecutionModel {
  constructor(
    account?: { readonly kind: string; readonly maxLeverage: number },
    makerBps?: number,
    takerBps?: number,
    latencyUs?: number,
    queueModel?: string,
  );
  static cash(): ExecutionModel;
  static crossMargin(maxLeverage?: number): ExecutionModel;
  static portfolioMargin(): ExecutionModel;
  feesBps(makerBps: number, takerBps: number): ExecutionModel;
  setLatencyUs(latencyUs: number): ExecutionModel;
  setQueueModel(queueModel: string): ExecutionModel;
}
```

<a id="stratyx-risklimits"></a>

### RiskLimits

No additional description in the package source.

```typescript
export declare class RiskLimits {
  constructor(options?: {
    maxPositionPct?: number;
    maxOrderLots?: number;
    maxPositionLots?: number;
    maxDrawdownPct?: number;
    priceCollarBps?: number;
  });
}
```

<a id="stratyx-execution"></a>

### Execution

No additional description in the package source.

```typescript
export declare const Execution: {
  readonly Market: 'Market';
```

<a id="stratyx-optimizer"></a>

### Optimizer

No additional description in the package source.

```typescript
export declare const Optimizer: {
  readonly EqualWeight: 'EqualWeight';
```

<a id="stratyx-covariance"></a>

### Covariance

No additional description in the package source.

```typescript
export declare const Covariance: {
  readonly Sample: 'Sample';
```

<a id="stratyx-mlmodelspec"></a>

### MlModelSpec

No additional description in the package source.

```typescript
export declare const MlModelSpec: {
  walkForwardRidgeGbdt(
    features: readonly string[],
    options?: {
      targetHorizonBars?: number;
```

<a id="stratyx-runner"></a>

### Runner

No additional description in the package source.

```typescript
export declare const Runner: {
  backtest(
    strategy: {
      initialize(ctx: Record<string, any>): void;
```

<a id="stratyx-init"></a>

### init

No additional description in the package source.

```typescript
export default function init(
  module_or_path?: { module_or_path: InitInput | Promise<InitInput> } | InitInput | Promise<InitInput>,
): Promise<InitOutput>;
```

## stratyx/client.js

<a id="stratyx-client-js-validationissue"></a>

### ValidationIssue

No additional description in the package source.

```typescript
export interface ValidationIssue {
  readonly path: string;
  readonly message: string;
}
```

<a id="stratyx-client-js-validationerror"></a>

### ValidationError

No additional description in the package source.

```typescript
export declare class ValidationError extends Error {
  readonly issues: ValidationIssue[];
  constructor(message: string, issues: ValidationIssue[]);
}
```

<a id="stratyx-client-js-workerreplayresponse"></a>

### WorkerReplayResponse

No additional description in the package source.

```typescript
export interface WorkerReplayResponse {
  readonly netPnlCash: number;
  readonly fillCount: number;
  readonly makerFillRatio: number;
  readonly finalInventoryLots: number;
  readonly cancelRejectRaces: number;
  readonly midPrices: Float64Array;
  readonly inventories: Float64Array;
  readonly reportText: string;
  readonly reportHtml: string;
}
```

<a id="stratyx-client-js-workerbasketresponse"></a>

### WorkerBasketResponse

No additional description in the package source.

```typescript
export interface WorkerBasketResponse {
  readonly nAssets: number;
  readonly steps: number;
  readonly expectedImpactCost: number;
  readonly executionVariance: number;
  readonly inventoryMatrix: Float64Array;
  readonly tradeListMatrix: Float64Array;
  readonly reportText: string;
  readonly reportHtml: string;
}
```

<a id="stratyx-client-js-workerbacktestresponse"></a>

### WorkerBacktestResponse

No additional description in the package source.

```typescript
export interface WorkerBacktestResponse {
  readonly annualizedSharpe: number;
  readonly probabilisticSharpeProb: number;
  readonly maxDrawdownPct: number;
  readonly finalEquity: number;
  readonly totalCostCash: number;
  readonly equityCurve: Float64Array;
  readonly netReturns: Float64Array;
  readonly reportText: string;
  readonly reportHtml: string;
}
```

<a id="stratyx-client-js-workertournamentresponse"></a>

### WorkerTournamentResponse

No additional description in the package source.

```typescript
export interface WorkerTournamentResponse {
  readonly pbo: number;
  readonly candidates: Array<Record<string, unknown>>;
  readonly reportText: string;
  readonly reportHtml: string;
}
```

<a id="stratyx-client-js-workerwalkforwardresponse"></a>

### WorkerWalkForwardResponse

No additional description in the package source.

```typescript
export interface WorkerWalkForwardResponse {
  readonly oosSharpe: number;
  readonly meanIsSharpe: number;
  readonly sharpeRetentionRatio: number;
  readonly oosEquityCurve: Float64Array;
  readonly folds: Array<Record<string, unknown>>;
  readonly reportText: string;
  readonly reportHtml: string;
}
```

<a id="stratyx-client-js-workertcaresponse"></a>

### WorkerTcaResponse

No additional description in the package source.

```typescript
export interface WorkerTcaResponse {
  readonly totalShortfallBps: number;
  readonly totalShortfallCash: number;
  readonly venueScorecards: Array<Record<string, unknown>>;
  readonly reportText: string;
  readonly reportHtml: string;
}
```

<a id="stratyx-client-js-stratyxworkerclient"></a>

### StratyxWorkerClient

No additional description in the package source.

```typescript
export declare class StratyxWorkerClient {
  static create(workerUrl?: URL | string): Promise<StratyxWorkerClient>;
  request<T = unknown>(
    method: string,
    params?: Record<string, unknown>,
    transfer?: Transferable[],
  ): Promise<T>;
  version(): Promise<string>;
  replayL3(params: {
    l3Csv?: string;
    priceScale?: number;
    strategy: StrategySpec | Record<string, unknown>;
    risk?: RiskPolicy | Record<string, unknown>;
  }): Promise<WorkerReplayResponse>;
  compareExecution(params: {
    l3Csv?: string;
    priceScale?: number;
    mandate?: OrderMandate | Record<string, unknown>;
    methods: Array<ExecMethod | Record<string, unknown>>;
  }): Promise<{
    readonly trajectories: Array<Record<string, unknown>>;
    readonly reportText: string;
    readonly reportHtml: string;
  }>;
  solveBasketExecution(params: {
    symbols: string[];
    spec: Record<string, unknown>;
  }): Promise<WorkerBasketResponse>;
  backtestWeights(params: {
    name: string;
    weights: Float64Array | number[];
    barsCsv?: string;
    priceScale?: number;
    fundamentalsCsv?: string;
    initialEquity?: number;
    periodsPerYear?: number;
    transferWeights?: boolean;
  }): Promise<WorkerBacktestResponse>;
  backtestTournament(params: {
    barsCsv?: string;
    priceScale?: number;
    fundamentalsCsv?: string;
    candidates: Array<[string, StrategySpec | Record<string, unknown>]>;
  }): Promise<WorkerTournamentResponse>;
  walkForward(params: {
    barsCsv?: string;
    priceScale?: number;
    fundamentalsCsv?: string;
    mode: Record<string, unknown>;
    candidates: Array<[string, StrategySpec | Record<string, unknown>]>;
  }): Promise<WorkerWalkForwardResponse>;
  evaluateTca(params?: { fillsCsv?: string }): Promise<WorkerTcaResponse>;
  almgrenChriss(params: {
    initialQty: number;
    horizonSec: number;
    steps: number;
    volatility: number;
    tempImpactEta: number;
    riskAversion: number;
  }): Promise<{ readonly schedule: Float64Array }>;
  terminate(): Promise<void>;
}
```

## stratyx/types

<a id="stratyx-types-validationissue"></a>

### ValidationIssue

No additional description in the package source.

```typescript
export interface ValidationIssue {
  path: string;
  message: string;
}
```

<a id="stratyx-types-strategyspecavellanedastoikov"></a>

### StrategySpecAvellanedaStoikov

No additional description in the package source.

```typescript
export interface StrategySpecAvellanedaStoikov {
  type: "avellaneda_stoikov";
  risk_aversion_gamma: number;
  intensity_kappa: number;
  volatility_ticks: number;
  horizon_sec: number;
  quote_lots: number;
  max_inventory_lots: number;
  hysteresis_ticks: number;
}
```

<a id="stratyx-types-strategyspecglftmarketmaker"></a>

### StrategySpecGlftMarketMaker

No additional description in the package source.

```typescript
export interface StrategySpecGlftMarketMaker {
  type: "glft_market_maker";
  gamma: number;
  sigma_ticks: number;
  intensity_a: number;
  kappa: number;
  quote_lots: number;
  max_inventory_lots: number;
}
```

<a id="stratyx-types-strategyspecoptionsmarketmaker"></a>

### StrategySpecOptionsMarketMaker

No additional description in the package source.

```typescript
export interface StrategySpecOptionsMarketMaker {
  type: "options_market_maker";
  atm_vol: number;
  svi_rho: number;
  half_spread_ticks: number;
  vega_skew_coeff: number;
  mmp_max_fills: number;
}
```

<a id="stratyx-types-strategyspecdefiammlp"></a>

### StrategySpecDefiAmmLp

No additional description in the package source.

```typescript
export interface StrategySpecDefiAmmLp {
  type: "defi_amm_lp";
  price_lower: number;
  price_upper: number;
  liquidity: number;
  hedge_band_token0: number;
}
```

<a id="stratyx-types-strategyspeckalmanpairs"></a>

### StrategySpecKalmanPairs

No additional description in the package source.

```typescript
export interface StrategySpecKalmanPairs {
  type: "kalman_pairs";
  entry_z: number;
  exit_z: number;
  stop_z: number;
  gross_leverage: number;
}
```

<a id="stratyx-types-strategyspectrendcarry"></a>

### StrategySpecTrendCarry

No additional description in the package source.

```typescript
export interface StrategySpecTrendCarry {
  type: "trend_carry";
  lookback_bars: number;
  carry_weight: number;
  target_annual_vol: number;
}
```

<a id="stratyx-types-strategyspeccrosssectionalfactor"></a>

### StrategySpecCrossSectionalFactor

No additional description in the package source.

```typescript
export interface StrategySpecCrossSectionalFactor {
  type: "cross_sectional_factor";
  metric: string;
  quantile_fraction: number;
  gross_leverage: number;
}
```

<a id="stratyx-types-strategyspecmlmicrostructure"></a>

### StrategySpecMlMicrostructure

No additional description in the package source.

```typescript
export interface StrategySpecMlMicrostructure {
  type: "ml_microstructure";
  entry_threshold: number;
  ofi_weight: number;
  imbalance_weight: number;
  order_lots: number;
}
```

<a id="stratyx-types-strategyspecjohansenbasket"></a>

### StrategySpecJohansenBasket

No additional description in the package source.

```typescript
export interface StrategySpecJohansenBasket {
  type: "johansen_basket";
  lookback_bars: number;
  entry_z: number;
  exit_z: number;
  gross_leverage: number;
}
```

<a id="stratyx-types-strategyspecmodularpipeline"></a>

### StrategySpecModularPipeline

No additional description in the package source.

```typescript
export interface StrategySpecModularPipeline {
  type: "modular_pipeline";
  momentum_lookback: number;
  pipeline: unknown;
}
```

<a id="stratyx-types-strategyspeccustomweights"></a>

### StrategySpecCustomWeights

No additional description in the package source.

```typescript
export interface StrategySpecCustomWeights {
  type: "custom_weights";
  name: string;
  weights: Array<number>;
}
```

<a id="stratyx-types-strategyspec"></a>

### StrategySpec

No additional description in the package source.

```typescript
export type StrategySpec = StrategySpecAvellanedaStoikov | StrategySpecGlftMarketMaker | StrategySpecOptionsMarketMaker | StrategySpecDefiAmmLp | StrategySpecKalmanPairs | StrategySpecTrendCarry | StrategySpecCrossSectionalFactor | StrategySpecMlMicrostructure | StrategySpecJohansenBasket | StrategySpecModularPipeline | StrategySpecCustomWeights;
```

<a id="stratyx-types-execmethodtwap"></a>

### ExecMethodTwap

No additional description in the package source.

```typescript
export interface ExecMethodTwap {
  type: "twap";
}
```

<a id="stratyx-types-execmethodvwap"></a>

### ExecMethodVwap

No additional description in the package source.

```typescript
export interface ExecMethodVwap {
  type: "vwap";
  u_shape_curvature: number;
}
```

<a id="stratyx-types-execmethodpov"></a>

### ExecMethodPov

No additional description in the package source.

```typescript
export interface ExecMethodPov {
  type: "pov";
  target_rate: number;
}
```

<a id="stratyx-types-execmethodalmgrenchriss"></a>

### ExecMethodAlmgrenChriss

No additional description in the package source.

```typescript
export interface ExecMethodAlmgrenChriss {
  type: "almgren_chriss";
  risk_aversion_lambda: number;
  alpha_drift: number;
}
```

<a id="stratyx-types-execmethodobizhaevawang"></a>

### ExecMethodObizhaevaWang

No additional description in the package source.

```typescript
export interface ExecMethodObizhaevaWang {
  type: "obizhaeva_wang";
  resilience_rho: number;
}
```

<a id="stratyx-types-execmethod"></a>

### ExecMethod

No additional description in the package source.

```typescript
export type ExecMethod = ExecMethodTwap | ExecMethodVwap | ExecMethodPov | ExecMethodAlmgrenChriss | ExecMethodObizhaevaWang;
```

<a id="stratyx-types-ordermandate"></a>

### OrderMandate

No additional description in the package source.

```typescript
export interface OrderMandate {
  symbol: unknown;
  side: unknown;
  total_qty: number;
  horizon_minutes: number;
  slices: number;
  arrival_price: number;
  volatility_per_min: number;
  temp_impact_eta: number;
  perm_impact_gamma: number;
}
```

<a id="stratyx-types-riskpolicy"></a>

### RiskPolicy

No additional description in the package source.

```typescript
export interface RiskPolicy {
  max_order_lots: number;
  max_position_lots: number;
  price_collar_whole_bps: number;
  max_drawdown_cash: number;
  max_otr: number;
  otr_grace_orders: number;
  duplicate_window_ns: number;
  max_identical_orders: number;
}
```

<a id="stratyx-types-implementationshortfallbreakdown"></a>

### ImplementationShortfallBreakdown

No additional description in the package source.

```typescript
export interface ImplementationShortfallBreakdown {
  delay_cost_cash: number;
  execution_impact_cash: number;
  opportunity_cost_cash: number;
  explicit_fees_cash: number;
  total_shortfall_cash: number;
  total_shortfall_bps: number;
}
```

<a id="stratyx-types-venuescorecard"></a>

### VenueScorecard

No additional description in the package source.

```typescript
export interface VenueScorecard {
  venue: string;
  fill_count: number;
  total_qty: number;
  volume_share: number;
  spread_capture_bps: number;
  adverse_selection_1s_bps: number;
  net_rebate_bps: number;
  net_markout_1s_bps: number;
}
```

<a id="stratyx-types-cscvpboresult"></a>

### CscvPboResult

No additional description in the package source.

```typescript
export interface CscvPboResult {
  pbo: number;
  mean_oos_relative_rank: number;
  mean_logit: number;
  combinations_evaluated: number;
}
```
