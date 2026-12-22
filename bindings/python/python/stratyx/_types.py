"""Auto-generated Stratyx TypedDict and Literal definitions from `schema/*.schema.json`.

DO NOT EDIT MANUALLY — regenerate via `python3 scripts/generate_types.py`.
"""

from __future__ import annotations

from typing import Any, Literal, TypeAlias, TypedDict


class ValidationIssueDict(TypedDict):
    path: str
    message: str

class StrategySpecDictAvellanedaStoikov(TypedDict):
    type: Literal["avellaneda_stoikov"]
    risk_aversion_gamma: float
    intensity_kappa: float
    volatility_ticks: float
    horizon_sec: float
    quote_lots: int
    max_inventory_lots: int
    hysteresis_ticks: int

class StrategySpecDictGlftMarketMaker(TypedDict):
    type: Literal["glft_market_maker"]
    gamma: float
    sigma_ticks: float
    intensity_a: float
    kappa: float
    quote_lots: int
    max_inventory_lots: int

class StrategySpecDictOptionsMarketMaker(TypedDict):
    type: Literal["options_market_maker"]
    atm_vol: float
    svi_rho: float
    half_spread_ticks: float
    vega_skew_coeff: float
    mmp_max_fills: int

class StrategySpecDictDefiAmmLp(TypedDict):
    type: Literal["defi_amm_lp"]
    price_lower: float
    price_upper: float
    liquidity: float
    hedge_band_token0: float

class StrategySpecDictKalmanPairs(TypedDict):
    type: Literal["kalman_pairs"]
    entry_z: float
    exit_z: float
    stop_z: float
    gross_leverage: float

class StrategySpecDictTrendCarry(TypedDict):
    type: Literal["trend_carry"]
    lookback_bars: int
    carry_weight: float
    target_annual_vol: float

class StrategySpecDictCrossSectionalFactor(TypedDict):
    type: Literal["cross_sectional_factor"]
    metric: str
    quantile_fraction: float
    gross_leverage: float

class StrategySpecDictMlMicrostructure(TypedDict):
    type: Literal["ml_microstructure"]
    entry_threshold: float
    ofi_weight: float
    imbalance_weight: float
    order_lots: int

class StrategySpecDictJohansenBasket(TypedDict):
    type: Literal["johansen_basket"]
    lookback_bars: int
    entry_z: float
    exit_z: float
    gross_leverage: float

class StrategySpecDictModularPipeline(TypedDict):
    type: Literal["modular_pipeline"]
    momentum_lookback: int
    pipeline: Any

class StrategySpecDictCustomWeights(TypedDict):
    type: Literal["custom_weights"]
    name: str
    weights: list[float]

StrategySpecDict: TypeAlias = StrategySpecDictAvellanedaStoikov | StrategySpecDictGlftMarketMaker | StrategySpecDictOptionsMarketMaker | StrategySpecDictDefiAmmLp | StrategySpecDictKalmanPairs | StrategySpecDictTrendCarry | StrategySpecDictCrossSectionalFactor | StrategySpecDictMlMicrostructure | StrategySpecDictJohansenBasket | StrategySpecDictModularPipeline | StrategySpecDictCustomWeights

class ExecMethodDictTwap(TypedDict):
    type: Literal["twap"]

class ExecMethodDictVwap(TypedDict):
    type: Literal["vwap"]
    u_shape_curvature: float

class ExecMethodDictPov(TypedDict):
    type: Literal["pov"]
    target_rate: float

class ExecMethodDictAlmgrenChriss(TypedDict):
    type: Literal["almgren_chriss"]
    risk_aversion_lambda: float
    alpha_drift: float

class ExecMethodDictObizhaevaWang(TypedDict):
    type: Literal["obizhaeva_wang"]
    resilience_rho: float

ExecMethodDict: TypeAlias = ExecMethodDictTwap | ExecMethodDictVwap | ExecMethodDictPov | ExecMethodDictAlmgrenChriss | ExecMethodDictObizhaevaWang

class OrderMandateDict(TypedDict):
    symbol: Any
    side: Any
    total_qty: float
    horizon_minutes: float
    slices: int
    arrival_price: float
    volatility_per_min: float
    temp_impact_eta: float
    perm_impact_gamma: float

class RiskPolicyDict(TypedDict):
    max_order_lots: int
    max_position_lots: int
    price_collar_whole_bps: int
    max_drawdown_cash: float
    max_otr: float
    otr_grace_orders: int
    duplicate_window_ns: int
    max_identical_orders: int

class TcaBreakdownDict(TypedDict):
    delay_cost_cash: float
    execution_impact_cash: float
    opportunity_cost_cash: float
    explicit_fees_cash: float
    total_shortfall_cash: float
    total_shortfall_bps: float

class VenueScorecardDict(TypedDict):
    venue: str
    fill_count: int
    total_qty: float
    volume_share: float
    spread_capture_bps: float
    adverse_selection_1s_bps: float
    net_rebate_bps: float
    net_markout_1s_bps: float

class CscvPboDict(TypedDict):
    pbo: float
    mean_oos_relative_rank: float
    mean_logit: float
    combinations_evaluated: int
