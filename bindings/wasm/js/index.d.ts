/// <reference lib="esnext.disposable" />

import type {
  ExecMethod as ExecMethodSpec,
  ImplementationShortfallBreakdown,
  ImplementationShortfallInput,
  OrderMandate as OrderMandateSpec,
  RiskPolicy as RiskPolicySpec,
  StrategySpec,
} from './types.js';
import type { InitInput, InitOutput, SyncInitInput } from './stratyx.js';

export type { InitInput, InitOutput, SyncInitInput };

export interface ValidationIssue {
  readonly path: string;
  readonly message: string;
}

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

export interface LimitOrderOptions {
  readonly postOnly?: boolean;
  readonly postOnlySlide?: boolean;
  readonly ioc?: boolean;
}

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

export type CustomReplayHandler =
  | ((ctx: ReplayContext, bbo: BboSnapshot) => void)
  | {
      onBookTop(ctx: ReplayContext, bbo: BboSnapshot): void;
      onFill?(orderId: number, side: 'Buy' | 'Sell', price: number, qty: number): void;
    };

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

export interface BacktestOptions {
  readonly initialEquity?: number;
  readonly periodsPerYear?: number;
  readonly benchmark?: string;
  readonly benchmarkReturns?: {
    readonly name: string;
    readonly returns: Float64Array | readonly number[];
  };
}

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

export declare class Feed {
  private constructor();
  static fromL3Csv(csvText: string, priceScale?: number): Feed;
  static fromBarsCsv(csvText: string, priceScale?: number): Feed;
  static fromDbnBytes(symbol: string, rawBytes: Uint8Array, tick1e9: number): Feed;
  static fromFramedDbn(fallbackSymbol: string, rawBytes: Uint8Array, tick1e9: number): Feed;
  static datasetL3Equity(): Feed;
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

export declare class Universe {
  private constructor();
  static fromBarsCsv(
    barsCsv: string,
    priceScale?: number,
    fundamentalsCsv?: string,
    benchmarkBarsCsv?: string,
  ): Universe;
  static datasetMultiAsset(): Universe;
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

export declare const datasets: {
  file(
    name:
      | 'aapl_l3.csv'
      | 'multi_venue_fills.csv'
      | 'multi_asset_bars.csv'
      | 'pit_fundamentals.csv'
      | string,
  ): string;
  l3EquityFeed(): Feed;
  multiAssetUniverse(): Universe;
  executionMandate(): OrderMandateSpec;
  sampleFillsTca(): TcaRun;
};

export declare const Strategy: {
  avellanedaStoikov(options?: Record<string, unknown>): StrategySpec;
  glft(options?: Record<string, unknown>): StrategySpec;
  optionsMarketMaker(options?: Record<string, unknown>): StrategySpec;
  defiAmmLp(options?: Record<string, unknown>): StrategySpec;
  kalmanPairs(options?: Record<string, unknown>): StrategySpec;
  johansenBasket(options?: Record<string, unknown>): StrategySpec;
  trendCarry(options?: Record<string, unknown>): StrategySpec;
  pitFactor(metric?: string, options?: Record<string, unknown>): StrategySpec;
  modularPipeline(options?: Record<string, unknown>): StrategySpec;
  customWeights(name: string, weights: Float64Array | number[] | number[][]): StrategySpec;
};

export declare const ExecMethod: {
  twap(): ExecMethodSpec;
  vwap(uShapeCurvature?: number): ExecMethodSpec;
  pov(targetRate?: number): ExecMethodSpec;
  almgrenChriss(riskAversionLambda?: number, alphaDrift?: number): ExecMethodSpec;
  obizhaevaWang(resilienceRho?: number): ExecMethodSpec;
};

export declare const RiskPolicy: {
  institutionalDefault(overrides?: Partial<RiskPolicySpec> & Record<string, unknown>): RiskPolicySpec;
  create(overrides?: Partial<RiskPolicySpec> & Record<string, unknown>): RiskPolicySpec;
};

export declare const OrderMandate: {
  create(
    symbol: string,
    side: 'Buy' | 'Sell',
    totalQty: number,
    options?: Record<string, unknown>,
  ): OrderMandateSpec;
  buy(symbol: string, totalQty: number, options?: Record<string, unknown>): OrderMandateSpec;
  sell(symbol: string, totalQty: number, options?: Record<string, unknown>): OrderMandateSpec;
  solveBasket(
    symbols: string[] | string,
    spec: Record<string, unknown> | string,
  ): BasketExecutionRun;
};

export declare const Tca: {
  fromFillsCsv(csvText: string): TcaRun;
  evaluate(request: ImplementationShortfallInput | Record<string, unknown> | string): ImplementationShortfallBreakdown;
};

export declare function setShowHandler(
  handler?: ((html: string, element?: unknown) => void) | null,
): void;
export declare function solveBasketExecution(
  symbols: string[] | string,
  spec: Record<string, unknown> | string,
): BasketExecutionRun;
export declare function fitJohansen(
  nPeriods: number,
  nAssets: number,
  series: Float64Array | number[],
  arDiffLags?: number,
): Record<string, unknown>;
export declare function fitHawkes(timestampsSec: Float64Array | number[]): Record<string, unknown>;
export declare function calibrateSviSmile(
  forwardTicks: number,
  timeToExpiryYears: number,
  strikeVolQuotes: Array<[number, number]> | string,
  evalStrikes: Float64Array | number[],
): Float64Array;
export declare function portfolioRiskMetrics(
  returns: Float64Array | number[],
  periodsPerYear?: number,
  riskFreePerPeriod?: number,
): Record<string, unknown>;

export {
  almgrenChrissSchedule,
  americanOptionBaw,
  calibrateSviSmileVols,
  datasetExecutionMandateJson,
  datasetFile,
  datasetSampleTca,
  evaluateFillsTcaCsv,
  evaluateTcaJson,
  fitHawkesJson,
  fitJohansenJson,
  initSync,
  portfolioRiskMetricsJson,
  renderTearsheet,
  version,
} from './stratyx.js';

export default function init(
  module_or_path?: { module_or_path: InitInput | Promise<InitInput> } | InitInput | Promise<InitInput>,
): Promise<InitOutput>;
