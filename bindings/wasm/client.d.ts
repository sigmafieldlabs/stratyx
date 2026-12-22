import type { ExecMethod, OrderMandate, RiskPolicy, StrategySpec } from './types.js';

export interface ValidationIssue {
  readonly path: string;
  readonly message: string;
}

export declare class ValidationError extends Error {
  readonly issues: ValidationIssue[];
  constructor(message: string, issues: ValidationIssue[]);
}

export { ValidationError as StratyxValidationError };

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

export interface WorkerTournamentResponse {
  readonly pbo: number;
  readonly candidates: Array<Record<string, unknown>>;
  readonly reportText: string;
  readonly reportHtml: string;
}

export interface WorkerWalkForwardResponse {
  readonly oosSharpe: number;
  readonly meanIsSharpe: number;
  readonly sharpeRetentionRatio: number;
  readonly oosEquityCurve: Float64Array;
  readonly folds: Array<Record<string, unknown>>;
  readonly reportText: string;
  readonly reportHtml: string;
}

export interface WorkerTcaResponse {
  readonly totalShortfallBps: number;
  readonly totalShortfallCash: number;
  readonly venueScorecards: Array<Record<string, unknown>>;
  readonly reportText: string;
  readonly reportHtml: string;
}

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
