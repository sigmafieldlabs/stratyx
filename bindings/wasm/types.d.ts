// Auto-generated Stratyx TypeScript interfaces from `schema/*.schema.json`.
// DO NOT EDIT MANUALLY — regenerate via `python3 scripts/generate_types.py`.

export interface ValidationIssue {
  path: string;
  message: string;
}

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

export interface StrategySpecGlftMarketMaker {
  type: "glft_market_maker";
  gamma: number;
  sigma_ticks: number;
  intensity_a: number;
  kappa: number;
  quote_lots: number;
  max_inventory_lots: number;
}

export interface StrategySpecOptionsMarketMaker {
  type: "options_market_maker";
  atm_vol: number;
  svi_rho: number;
  half_spread_ticks: number;
  vega_skew_coeff: number;
  mmp_max_fills: number;
}

export interface StrategySpecDefiAmmLp {
  type: "defi_amm_lp";
  price_lower: number;
  price_upper: number;
  liquidity: number;
  hedge_band_token0: number;
}

export interface StrategySpecKalmanPairs {
  type: "kalman_pairs";
  entry_z: number;
  exit_z: number;
  stop_z: number;
  gross_leverage: number;
}

export interface StrategySpecTrendCarry {
  type: "trend_carry";
  lookback_bars: number;
  carry_weight: number;
  target_annual_vol: number;
}

export interface StrategySpecCrossSectionalFactor {
  type: "cross_sectional_factor";
  metric: string;
  quantile_fraction: number;
  gross_leverage: number;
}

export interface StrategySpecMlMicrostructure {
  type: "ml_microstructure";
  entry_threshold: number;
  ofi_weight: number;
  imbalance_weight: number;
  order_lots: number;
}

export interface StrategySpecJohansenBasket {
  type: "johansen_basket";
  lookback_bars: number;
  entry_z: number;
  exit_z: number;
  gross_leverage: number;
}

export interface StrategySpecModularPipeline {
  type: "modular_pipeline";
  momentum_lookback: number;
  pipeline: unknown;
}

export interface StrategySpecCustomWeights {
  type: "custom_weights";
  name: string;
  weights: Array<number>;
}

export type StrategySpec = StrategySpecAvellanedaStoikov | StrategySpecGlftMarketMaker | StrategySpecOptionsMarketMaker | StrategySpecDefiAmmLp | StrategySpecKalmanPairs | StrategySpecTrendCarry | StrategySpecCrossSectionalFactor | StrategySpecMlMicrostructure | StrategySpecJohansenBasket | StrategySpecModularPipeline | StrategySpecCustomWeights;

export interface ExecMethodTwap {
  type: "twap";
}

export interface ExecMethodVwap {
  type: "vwap";
  u_shape_curvature: number;
}

export interface ExecMethodPov {
  type: "pov";
  target_rate: number;
}

export interface ExecMethodAlmgrenChriss {
  type: "almgren_chriss";
  risk_aversion_lambda: number;
  alpha_drift: number;
}

export interface ExecMethodObizhaevaWang {
  type: "obizhaeva_wang";
  resilience_rho: number;
}

export type ExecMethod = ExecMethodTwap | ExecMethodVwap | ExecMethodPov | ExecMethodAlmgrenChriss | ExecMethodObizhaevaWang;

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

export interface ImplementationShortfallBreakdown {
  delay_cost_cash: number;
  execution_impact_cash: number;
  opportunity_cost_cash: number;
  explicit_fees_cash: number;
  total_shortfall_cash: number;
  total_shortfall_bps: number;
}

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

export interface CscvPboResult {
  pbo: number;
  mean_oos_relative_rank: number;
  mean_logit: number;
  combinations_evaluated: number;
}
