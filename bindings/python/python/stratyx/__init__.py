"""Python interface to the Stratyx Rust algorithmic trading and microstructure engine.

Designed in the SigmaField style (`Finalytics` & `TenorQuant`):
- Zero required runtime dependencies (PEP 3118 `array('d')` buffers out of the box, upgrading
  automatically to `numpy.ndarray` when `numpy` is installed);
- Direct ingestion of `pandas.DataFrame`, `polars.DataFrame`, `pyarrow.Table`, or record lists;
- Frozen `@dataclass(frozen=True)` outcomes with `print(out)` -> 80-column desk blotter,
  `_repr_html_()` -> Jupyter inline-SVG tearsheet, and `out.show()`.
"""

from __future__ import annotations

import csv
import io
import json
import os
import tempfile
import webbrowser
from array import array
from collections.abc import Callable, Mapping, Sequence
from dataclasses import dataclass
from enum import Enum
from pathlib import Path
from typing import Any

from ._types import (
    CscvPboDict,
    ExecMethodDict,
    OrderMandateDict,
    RiskPolicyDict,
    StrategySpecDict,
    TcaBreakdownDict,
    ValidationIssueDict,
    VenueScorecardDict,
)
from .stratyx import (
    BarEvent,
    Bbo,
    MftContext,
    NativeBacktestRun,
    NativeBarRecord as BarRecord,
    NativeBasketExecutionRun,
    NativeBboQuote as BboQuote,
    NativeBollingerIndicator as BollingerIndicator,
    NativeCoarseAsset as CoarseAsset,
    NativeDataSlice as DataSlice,
    NativeExecutionComparison,
    NativeFeed,
    NativeFineFundamental as FineFundamental,
    NativeKalmanSpreadIndicator as KalmanSpreadIndicator,
    NativeMlModelIndicator as MlModelIndicator,
    NativeReplayRun,
    NativeScalarIndicator as ScalarIndicator,
    NativeScriptBacktestRun,
    NativeSetupContext as SetupContext,
    NativeStrategyComparison,
    NativeSviSurfaceIndicator as SviSurfaceIndicator,
    NativeSymbolHandle as SymbolHandle,
    NativeTcaRun,
    NativeTradeContext as TradeContext,
    NativeUniverse,
    NativeWalkForwardRun,
    ReplayContext,
    Report,
    almgren_chriss_schedule as _raw_almgren_chriss_schedule,
    american_option_baw as _raw_american_option_baw,
    calibrate_svi_smile_vols as _raw_calibrate_svi_smile_vols,
    dataset_execution_mandate_json,
    dataset_file,
    dataset_sample_tca,
    evaluate_fills_tca_csv,
    evaluate_tca_json as _raw_evaluate_tca_json,
    fit_hawkes_json as _raw_fit_hawkes_json,
    fit_johansen_json as _raw_fit_johansen_json,
    list_strategy_templates_json as _raw_list_strategy_templates_json,
    portfolio_risk_metrics_json as _raw_portfolio_risk_metrics_json,
    render_tearsheet as _raw_render_tearsheet,
    run_mft_bars_backtest_json as _raw_run_mft_bars_backtest_json,
    run_strategy_script as _raw_run_strategy_script,
    simulate_concentrated_amm_json as _raw_simulate_concentrated_amm_json,
    solve_basket_execution as _raw_solve_basket_execution,
    version,
)

try:
    import numpy as _np  # type: ignore[import-not-found]
except ImportError:  # pragma: no cover - optional zero-dep runtime
    _np = None

_VALIDATION_PREFIX = "STRX_VALIDATION_JSON:"
_SHOW_HANDLER: Callable[[str], None] | None = None


def _as_buffer(values: Sequence[float]) -> Any:
    """Returns a `numpy.ndarray` (`float64`) when NumPy is installed, else a PEP 3118 `array('d')`."""
    buf = array("d", values)
    if _np is not None:
        return _np.frombuffer(buf, dtype=_np.float64).copy()
    return buf


def _flatten_weights(weights: Any) -> list[float]:
    """Flattens a 1D/2D Python sequence or NumPy `ndarray` into a row-major `list[float]`."""
    if hasattr(weights, "ravel") and callable(weights.ravel):
        return [float(x) for x in weights.ravel().tolist()]
    if isinstance(weights, Sequence) and not isinstance(weights, (str, bytes, bytearray)):
        if len(weights) > 0 and isinstance(weights[0], Sequence) and not isinstance(
            weights[0], (str, bytes, bytearray)
        ):
            return [float(x) for row in weights for x in row]
        return [float(x) for x in weights]
    raise TypeError("weights must be a 1D/2D sequence of floats or a numpy.ndarray")


class ValidationError(ValueError):
    """Multi-issue domain validation error carrying structured `.issues` paths and messages."""

    issues: list[ValidationIssueDict]

    def __init__(self, message: str, issues: list[ValidationIssueDict]) -> None:
        super().__init__(message)
        self.issues = issues


def _call_checked(fn: Callable[..., Any], *args: Any, **kwargs: Any) -> Any:
    try:
        return fn(*args, **kwargs)
    except ValueError as exc:
        raw = str(exc)
        if raw.startswith(_VALIDATION_PREFIX):
            payload, _, msg = raw[len(_VALIDATION_PREFIX) :].partition("\n")
            issues: list[ValidationIssueDict] = json.loads(payload)
            raise ValidationError(msg or payload, issues) from None
        raise


def _to_json_arg(obj: str | Mapping[str, Any] | Sequence[Any]) -> str:
    return obj if isinstance(obj, str) else json.dumps(obj)


def _tabular_to_csv(table: Any, columns: Sequence[str]) -> str:
    """Converts a `pandas.DataFrame`, `polars.DataFrame`, `pyarrow.Table`, or sequence of dicts to CSV."""
    if hasattr(table, "write_csv") and callable(table.write_csv):
        # Polars DataFrame
        polars_csv = table.select(list(columns)).write_csv()
        if isinstance(polars_csv, str):
            return polars_csv
    if hasattr(table, "to_csv") and callable(table.to_csv):
        # Pandas DataFrame
        return str(table.loc[:, list(columns)].to_csv(index=False))
    if hasattr(table, "to_pylist") and callable(table.to_pylist):
        # PyArrow Table
        table = table.to_pylist()
    if isinstance(table, Sequence):
        buf = io.StringIO()
        writer = csv.writer(buf)
        writer.writerow(columns)
        for row in table:
            if isinstance(row, Mapping):
                writer.writerow([row[col] for col in columns])
            else:
                writer.writerow(list(row))
        return buf.getvalue()
    raise TypeError(
        "expected a pandas.DataFrame, polars.DataFrame, pyarrow.Table, or sequence of row dicts"
    )


def set_show_handler(handler: Callable[[str], None] | None) -> None:
    """Registers a custom callback receiving self-contained HTML5 tearsheet strings on `.show()`."""
    global _SHOW_HANDLER
    _SHOW_HANDLER = handler


def show_html(html: str) -> str | None:
    """Displays a Stratyx HTML5 tearsheet via the custom handler, IPython notebook, or browser."""
    if _SHOW_HANDLER is not None:
        _SHOW_HANDLER(html)
        return None
    try:
        from IPython import get_ipython  # type: ignore[import-not-found]
        from IPython.display import HTML, display  # type: ignore[import-not-found]

        if get_ipython() is not None:
            display(HTML(html))
            return None
    except ImportError:
        pass

    with tempfile.NamedTemporaryFile("w", suffix=".html", delete=False, encoding="utf-8") as tmp:
        tmp.write(html)
        path = Path(tmp.name)
    if not os.environ.get("STRATYX_NO_BROWSER"):
        webbrowser.open(path.as_uri())
    return str(path)


class _OutcomeDisplayMixin:
    """Uniform SigmaField display protocol (`print(res)`, Jupyter `_repr_html_`, `res.show()`)."""

    report: Report

    def to_text(self) -> str:
        return self.report.text()

    def text(self) -> str:
        return self.report.text()

    def to_html(self) -> str:
        return self.report.to_html()

    def show(self) -> str | None:
        return show_html(self.report.to_html())

    def _repr_html_(self) -> str:
        return self.report.to_html()

    def __str__(self) -> str:
        return self.report.text()


@dataclass(frozen=True)
class ReplayOutcome(_OutcomeDisplayMixin):
    """Queue-position-aware L3 strategy replay outcome."""

    net_pnl_cash: float
    fill_count: int
    maker_fill_ratio: float
    final_inventory_lots: int
    cancel_reject_races: int
    mid_prices: Any
    inventories: Any
    results: dict[str, Any]
    report: Report


@dataclass(frozen=True)
class ExecutionOutcome(_OutcomeDisplayMixin):
    """Side-by-side multi-algorithm agency execution frontier outcome."""

    trajectories: list[dict[str, Any]]
    report: Report


@dataclass(frozen=True)
class BasketExecutionOutcome(_OutcomeDisplayMixin):
    """Coupled Multi-Asset Cross-Impact Matrix Almgren-Chriss basket execution outcome."""

    n_assets: int
    steps: int
    expected_impact_cost: float
    execution_variance: float
    inventory_matrix: Any
    trade_list_matrix: Any
    report: Report


@dataclass(frozen=True)
class BacktestOutcome(_OutcomeDisplayMixin):
    """Multi-asset vectorised backtest outcome with institutional risk & tail-VaR metrics."""

    annualized_sharpe: float
    probabilistic_sharpe_prob: float
    max_drawdown_pct: float
    final_equity: float
    total_cost_cash: float
    equity_curve: Any
    net_returns: Any
    risk_metrics: dict[str, Any] | None
    results: dict[str, Any]
    report: Report


@dataclass(frozen=True)
class TournamentOutcome(_OutcomeDisplayMixin):
    """Multi-strategy tournament outcome with `DSR` and `CSCV / PBO` overfitting probability."""

    pbo: float | None
    cscv: CscvPboDict | None
    candidates: list[dict[str, Any]]
    report: Report


@dataclass(frozen=True)
class WalkForwardOutcome(_OutcomeDisplayMixin):
    """Zero-lookahead Out-of-Sample Walk-Forward or Holdout validation outcome."""

    oos_sharpe: float
    mean_is_sharpe: float
    sharpe_retention_ratio: float
    oos_equity_curve: Any
    folds: list[dict[str, Any]]
    report: Report


@dataclass(frozen=True)
class BarStepContext:
    """Zero-lookahead causal period view (`0..=period_index`) for custom multi-asset strategies."""

    period_index: int
    n_assets: int
    symbols: tuple[str, ...]
    timestamp_ns: int
    close_prices: Any
    price_history: Any
    return_history: Any
    _universe: Universe

    def fundamental(self, symbol: str, metric: str) -> float | None:
        """Latest Point-in-Time (`known_at_ns <= timestamp_ns`) metric value for `(symbol, metric)`."""
        return self._universe.fundamental_as_of(symbol, metric, self.timestamp_ns)


@dataclass(frozen=True)
class TcaOutcome(_OutcomeDisplayMixin):
    """Post-trade Perold 4-part Implementation Shortfall & MiFID II Venue Scorecard outcome."""

    total_shortfall_bps: float
    total_shortfall_cash: float
    shortfall: TcaBreakdownDict
    venue_scorecards: list[VenueScorecardDict]
    report: Report


def _wrap_replay(native: NativeReplayRun) -> ReplayOutcome:
    return ReplayOutcome(
        net_pnl_cash=native.net_pnl_cash,
        fill_count=native.fill_count,
        maker_fill_ratio=native.maker_fill_ratio,
        final_inventory_lots=native.final_inventory_lots,
        cancel_reject_races=native.cancel_reject_races,
        mid_prices=_as_buffer(native.mid_prices()),
        inventories=_as_buffer(native.inventories()),
        results=json.loads(native.results_json()),
        report=native.report(),
    )


def _wrap_backtest(native: NativeBacktestRun) -> BacktestOutcome:
    res = json.loads(native.results_json())
    return BacktestOutcome(
        annualized_sharpe=native.annualized_sharpe,
        probabilistic_sharpe_prob=native.probabilistic_sharpe_prob,
        max_drawdown_pct=native.max_drawdown_pct,
        final_equity=native.final_equity,
        total_cost_cash=native.total_cost_cash,
        equity_curve=_as_buffer(native.equity_curve()),
        net_returns=_as_buffer(native.net_returns()),
        risk_metrics=res.get("risk_metrics"),
        results=res,
        report=native.report(),
    )


def _wrap_tca(native: NativeTcaRun) -> TcaOutcome:
    return TcaOutcome(
        total_shortfall_bps=native.total_shortfall_bps,
        total_shortfall_cash=native.total_shortfall_cash,
        shortfall=json.loads(native.shortfall_json()),
        venue_scorecards=json.loads(native.venue_scorecards_json()),
        report=native.report(),
    )


class Strategy:
    """Ergonomic Python builders producing validated `StrategySpec` dictionaries, and base class for unified `Runner.backtest` scripts (`initialize` + `on_data`)."""

    def initialize(self, ctx: SetupContext) -> None:
        """Configures dates, cash, execution model, asset subscriptions, and stateful indicators."""

    def on_data(self, ctx: TradeContext, data: DataSlice) -> None:
        """Invoked causally on every aligned bar or Level-3 top-of-book step."""

    def on_end_of_algorithm(self, ctx: TradeContext) -> None:
        """Optional end-of-simulation callback for final logging or liquidation."""

    @staticmethod
    def avellaneda_stoikov(
        *,
        risk_aversion_gamma: float = 0.05,
        intensity_kappa: float = 1.2,
        volatility_ticks: float = 2.0,
        horizon_sec: float = 30.0,
        quote_lots: int = 25,
        max_inventory_lots: int = 250,
        hysteresis_ticks: int = 1,
    ) -> dict[str, Any]:
        return {
            "type": "avellaneda_stoikov",
            "risk_aversion_gamma": risk_aversion_gamma,
            "intensity_kappa": intensity_kappa,
            "volatility_ticks": volatility_ticks,
            "horizon_sec": horizon_sec,
            "quote_lots": quote_lots,
            "max_inventory_lots": max_inventory_lots,
            "hysteresis_ticks": hysteresis_ticks,
        }

    @staticmethod
    def glft(
        *,
        gamma: float = 0.05,
        sigma_ticks: float = 2.0,
        intensity_a: float = 1.5,
        kappa: float = 1.2,
        quote_lots: int = 25,
        max_inventory_lots: int = 200,
    ) -> dict[str, Any]:
        return {
            "type": "glft_market_maker",
            "gamma": gamma,
            "sigma_ticks": sigma_ticks,
            "intensity_a": intensity_a,
            "kappa": kappa,
            "quote_lots": quote_lots,
            "max_inventory_lots": max_inventory_lots,
        }

    @staticmethod
    def kalman_pairs(
        *,
        entry_z: float = 1.75,
        exit_z: float = 0.35,
        stop_z: float = 4.0,
        gross_leverage: float = 1.0,
    ) -> dict[str, Any]:
        return {
            "type": "kalman_pairs",
            "entry_z": entry_z,
            "exit_z": exit_z,
            "stop_z": stop_z,
            "gross_leverage": gross_leverage,
        }

    @staticmethod
    def trend_carry(
        *,
        lookback_bars: int = 5,
        carry_weight: float = 0.25,
        target_annual_vol: float = 0.12,
    ) -> dict[str, Any]:
        return {
            "type": "trend_carry",
            "lookback_bars": lookback_bars,
            "carry_weight": carry_weight,
            "target_annual_vol": target_annual_vol,
        }

    @staticmethod
    def pit_factor(
        metric: str = "eps",
        *,
        quantile_fraction: float = 0.25,
        gross_leverage: float = 1.0,
    ) -> dict[str, Any]:
        return {
            "type": "cross_sectional_factor",
            "metric": metric,
            "quantile_fraction": quantile_fraction,
            "gross_leverage": gross_leverage,
        }

    @staticmethod
    def johansen_basket(
        *,
        lookback_bars: int = 16,
        entry_z: float = 1.5,
        exit_z: float = 0.3,
        gross_leverage: float = 1.0,
    ) -> dict[str, Any]:
        return {
            "type": "johansen_basket",
            "lookback_bars": lookback_bars,
            "entry_z": entry_z,
            "exit_z": exit_z,
            "gross_leverage": gross_leverage,
        }

    @staticmethod
    def modular_pipeline(*, momentum_lookback: int = 3, slices: int = 2) -> dict[str, Any]:
        return {
            "type": "modular_pipeline",
            "momentum_lookback": momentum_lookback,
            "pipeline": {
                "universe_filter": {
                    "min_price": 5.0,
                    "min_adv_notional": 5_000_000.0,
                    "max_spread_bps": 35.0,
                    "max_constituents": 100,
                },
                "construction": {
                    "type": "dollar_neutral_ir_weighted",
                    "gross_leverage": 1.5,
                    "max_weight": 0.4,
                    "turnover_buffer": 0.01,
                },
                "execution": {"type": "twap_slices", "slices": slices},
                "risk_overlay": {
                    "drawdown_brake_start": 0.08,
                    "drawdown_hard_stop": 0.16,
                    "max_gross_leverage": 2.0,
                    "max_single_weight": 0.25,
                },
            },
        }

    @staticmethod
    def options_market_maker(
        *,
        atm_vol: float = 0.24,
        svi_rho: float = -0.35,
        half_spread_ticks: float = 2.0,
        vega_skew_coeff: float = 0.02,
        mmp_max_fills: int = 5,
    ) -> dict[str, Any]:
        return {
            "type": "options_market_maker",
            "atm_vol": atm_vol,
            "svi_rho": svi_rho,
            "half_spread_ticks": half_spread_ticks,
            "vega_skew_coeff": vega_skew_coeff,
            "mmp_max_fills": mmp_max_fills,
        }

    @staticmethod
    def defi_amm_lp(
        *,
        price_lower: float = 175.0,
        price_upper: float = 195.0,
        liquidity: float = 100_000.0,
        hedge_band_token0: float = 2.5,
    ) -> dict[str, Any]:
        return {
            "type": "defi_amm_lp",
            "price_lower": price_lower,
            "price_upper": price_upper,
            "liquidity": liquidity,
            "hedge_band_token0": hedge_band_token0,
        }

    @staticmethod
    def custom_weights(name: str, weights: Any) -> dict[str, Any]:
        """Packages a row-major (`n_periods × n_assets`) weight array or 2D NumPy matrix as a `StrategySpec`."""
        return {
            "type": "custom_weights",
            "name": name,
            "weights": _flatten_weights(weights),
        }


class ExecMethod:
    """Ergonomic Python constructors for agency execution algorithms."""

    @staticmethod
    def twap() -> dict[str, Any]:
        return {"type": "twap"}

    @staticmethod
    def vwap(u_shape_curvature: float = 1.2) -> dict[str, Any]:
        return {"type": "vwap", "u_shape_curvature": u_shape_curvature}

    @staticmethod
    def pov(target_rate: float = 0.10) -> dict[str, Any]:
        return {"type": "pov", "target_rate": target_rate}

    @staticmethod
    def almgren_chriss(
        risk_aversion_lambda: float = 1e-4,
        alpha_drift: float = 0.0,
    ) -> dict[str, Any]:
        return {
            "type": "almgren_chriss",
            "risk_aversion_lambda": risk_aversion_lambda,
            "alpha_drift": alpha_drift,
        }

    @staticmethod
    def obizhaeva_wang(resilience_rho: float = 0.15) -> dict[str, Any]:
        return {"type": "obizhaeva_wang", "resilience_rho": resilience_rho}


class OrderMandate:
    """Ergonomic parent-order & coupled multi-asset basket mandate constructors."""

    @staticmethod
    def buy(
        symbol: str,
        total_qty: float,
        *,
        horizon_minutes: float = 30.0,
        slices: int = 10,
        arrival_price: float = 100.0,
        volatility_per_min: float = 0.12,
        temp_impact_eta: float = 2.5e-5,
        perm_impact_gamma: float = 5.0e-6,
    ) -> dict[str, Any]:
        return {
            "symbol": symbol,
            "side": "Buy",
            "total_qty": total_qty,
            "horizon_minutes": horizon_minutes,
            "slices": slices,
            "arrival_price": arrival_price,
            "volatility_per_min": volatility_per_min,
            "temp_impact_eta": temp_impact_eta,
            "perm_impact_gamma": perm_impact_gamma,
        }

    @staticmethod
    def sell(
        symbol: str,
        total_qty: float,
        *,
        horizon_minutes: float = 30.0,
        slices: int = 10,
        arrival_price: float = 100.0,
        volatility_per_min: float = 0.12,
        temp_impact_eta: float = 2.5e-5,
        perm_impact_gamma: float = 5.0e-6,
    ) -> dict[str, Any]:
        m = OrderMandate.buy(
            symbol,
            total_qty,
            horizon_minutes=horizon_minutes,
            slices=slices,
            arrival_price=arrival_price,
            volatility_per_min=volatility_per_min,
            temp_impact_eta=temp_impact_eta,
            perm_impact_gamma=perm_impact_gamma,
        )
        m["side"] = "Sell"
        return m

    @staticmethod
    def solve_basket(
        symbols: Sequence[str],
        *,
        initial_quantities: Sequence[float],
        temp_impact_matrix: Sequence[float],
        covariance_matrix: Sequence[float],
        horizon_sec: float = 1800.0,
        steps: int = 10,
        risk_aversion: float = 1e-4,
        perm_impact_matrix: Sequence[float] | None = None,
    ) -> BasketExecutionOutcome:
        spec = {
            "initial_quantities": list(initial_quantities),
            "horizon_sec": horizon_sec,
            "steps": steps,
            "risk_aversion": risk_aversion,
            "temp_impact_matrix": list(temp_impact_matrix),
            "covariance_matrix": list(covariance_matrix),
            "perm_impact_matrix": list(perm_impact_matrix) if perm_impact_matrix is not None else None,
        }
        native: NativeBasketExecutionRun = _call_checked(
            _raw_solve_basket_execution,
            list(symbols),
            json.dumps(spec),
        )
        return BasketExecutionOutcome(
            n_assets=native.n_assets,
            steps=native.steps,
            expected_impact_cost=native.expected_impact_cost,
            execution_variance=native.execution_variance,
            inventory_matrix=_as_buffer(native.inventory_matrix()),
            trade_list_matrix=_as_buffer(native.trade_list_matrix()),
            report=native.report(),
        )


class RiskPolicy:
    """SEC Rule 15c3-5 / MiFID II RTS 6 & RTS 9 pre-trade risk policy constructor."""

    @staticmethod
    def create(
        *,
        max_order_lots: int = 500,
        max_position_lots: int = 2_500,
        price_collar_whole_bps: int = 150,
        max_drawdown_cash: float = 50_000.0,
        max_otr: float = 20.0,
    ) -> dict[str, Any]:
        return {
            "max_order_lots": max_order_lots,
            "max_position_lots": max_position_lots,
            "price_collar_whole_bps": price_collar_whole_bps,
            "max_drawdown_cash": max_drawdown_cash,
            "max_otr": max_otr,
        }


class Feed:
    """High-level single-instrument L3 / DBN / Parquet / Bar market feed."""

    def __init__(self, native: NativeFeed) -> None:
        self._native = native

    @classmethod
    def from_l3_csv(cls, csv_text: str, price_scale: float = 100.0) -> Feed:
        return cls(_call_checked(NativeFeed.from_l3_csv, csv_text, price_scale))

    @classmethod
    def from_bars_csv(cls, csv_text: str, price_scale: float = 100.0) -> Feed:
        return cls(_call_checked(NativeFeed.from_bars_csv, csv_text, price_scale))

    @classmethod
    def from_l3_dataframe(cls, table: Any, price_scale: float = 100.0) -> Feed:
        cols = ("ts_ns", "action", "symbol", "order_id", "side", "price", "qty")
        return cls.from_l3_csv(_tabular_to_csv(table, cols), price_scale=price_scale)

    @classmethod
    def from_dbn_bytes(cls, symbol: str, raw_bytes: bytes, tick_1e9: int) -> Feed:
        return cls(_call_checked(NativeFeed.from_dbn_bytes, symbol, raw_bytes, tick_1e9))

    @classmethod
    def from_framed_dbn(cls, fallback_symbol: str, raw_or_zst: bytes, tick_1e9: int) -> Feed:
        return cls(_call_checked(NativeFeed.from_framed_dbn, fallback_symbol, raw_or_zst, tick_1e9))

    @classmethod
    def from_parquet_bytes(cls, parquet_bytes: bytes, price_scale: float = 100.0) -> Feed:
        return cls(
            _call_checked(NativeFeed.from_book_events_parquet, parquet_bytes, price_scale)
        )

    @property
    def symbol(self) -> str:
        return self._native.symbol

    def event_count(self) -> int:
        return self._native.event_count()

    def resample(self, bar_spec: Mapping[str, Any] | str) -> list[dict[str, Any]]:
        raw = _call_checked(self._native.resample_json, _to_json_arg(bar_spec))
        return json.loads(raw)

    def replay(
        self,
        strategy: StrategySpecDict | Mapping[str, Any] | str,
        risk: RiskPolicyDict | Mapping[str, Any] | str | None = None,
    ) -> ReplayOutcome:
        strat_s = _to_json_arg(strategy)
        risk_s = _to_json_arg(risk) if risk is not None else None
        return _wrap_replay(_call_checked(self._native.replay, strat_s, risk_s))

    def replay_custom(
        self,
        name: str,
        strategy: Callable[[ReplayContext, Bbo], None] | Any,
        risk: RiskPolicyDict | Mapping[str, Any] | str | None = None,
    ) -> ReplayOutcome:
        """Replays a user-authored event-driven Python strategy (`fn(ctx, bbo)` or object with `.on_book_top(ctx, bbo)` / `.on_fill(...)`) inside the exact L3 FIFO queue simulator."""
        risk_s = _to_json_arg(risk) if risk is not None else None
        return _wrap_replay(_call_checked(self._native.replay_custom, name, strategy, risk_s))

    def compare_execution(
        self,
        mandate: OrderMandateDict | Mapping[str, Any] | str,
        methods: Sequence[ExecMethodDict | Mapping[str, Any]] | str,
    ) -> ExecutionOutcome:
        native: NativeExecutionComparison = _call_checked(
            self._native.compare_execution,
            _to_json_arg(mandate),
            _to_json_arg(methods),
        )
        return ExecutionOutcome(
            trajectories=json.loads(native.trajectories_json()),
            report=native.report(),
        )


class Universe:
    """Aligned multi-asset bar & Point-in-Time (`PIT`) fundamental research universe."""

    def __init__(self, native: NativeUniverse) -> None:
        self._native = native

    @classmethod
    def from_bars_csv(
        cls,
        bars_csv: str,
        price_scale: float = 100.0,
        *,
        fundamentals_csv: str | None = None,
        linear_cost_bps: int = 4,
        sqrt_impact_y: float = 0.35,
    ) -> Universe:
        return cls(
            _call_checked(
                NativeUniverse.from_csv,
                bars_csv,
                price_scale,
                fundamentals_csv,
                linear_cost_bps,
                sqrt_impact_y,
            )
        )

    @classmethod
    def from_dataframe(
        cls,
        bars_table: Any,
        price_scale: float = 100.0,
        *,
        fundamentals_table: Any | None = None,
        linear_cost_bps: int = 4,
        sqrt_impact_y: float = 0.35,
    ) -> Universe:
        bar_cols = ("symbol", "open_ns", "close_ns", "open", "high", "low", "close", "volume")
        bars_csv = _tabular_to_csv(bars_table, bar_cols)
        fund_csv = None
        if fundamentals_table is not None:
            fund_cols = ("symbol", "period_end_ns", "known_at_ns", "metric", "value")
            fund_csv = _tabular_to_csv(fundamentals_table, fund_cols)
        return cls.from_bars_csv(
            bars_csv,
            price_scale=price_scale,
            fundamentals_csv=fund_csv,
            linear_cost_bps=linear_cost_bps,
            sqrt_impact_y=sqrt_impact_y,
        )

    def symbols(self) -> list[str]:
        return self._native.symbols()

    def benchmark_names(self) -> list[str]:
        """Registered external market benchmarks attached to this `Universe` (e.g. `['SPY']`)."""
        return self._native.benchmark_names()

    @property
    def n_periods(self) -> int:
        return self._native.n_periods

    def close_prices(self) -> Any:
        """Aligned close prices (`(n_periods + 1, n_assets)` 2D `ndarray` when NumPy is installed, else row-major `array('d')`)."""
        raw = _as_buffer(self._native.close_prices())
        n_assets = len(self.symbols())
        if _np is not None and n_assets > 0:
            return raw.reshape((self.n_periods + 1, n_assets))
        return raw

    def period_returns(self) -> Any:
        """Aligned arithmetic period returns (`(n_periods, n_assets)` 2D `ndarray` when NumPy is installed, else row-major `array('d')`)."""
        raw = _as_buffer(self._native.period_returns())
        n_assets = len(self.symbols())
        if _np is not None and n_assets > 0:
            return raw.reshape((self.n_periods, n_assets))
        return raw

    def close_timestamps(self) -> list[int]:
        """Chronological bar close timestamps in Unix nanoseconds (`len == n_periods + 1`)."""
        return self._native.close_timestamps()

    def fundamental_as_of(self, symbol: str, metric: str, as_of_ns: int) -> float | None:
        """Look-ahead-safe Point-in-Time fundamental query (`known_at_ns <= as_of_ns`)."""
        return _call_checked(self._native.fundamental_as_of, symbol, metric, int(as_of_ns))

    def backtest(
        self,
        strategy: StrategySpecDict | Mapping[str, Any] | str,
        *,
        initial_equity: float = 1_000_000.0,
        periods_per_year: float = 252.0,
        benchmark: str | None = None,
        benchmark_returns: tuple[str, Sequence[float] | Any] | None = None,
    ) -> BacktestOutcome:
        bm_pair = None
        if benchmark_returns is not None:
            bm_name, bm_seq = benchmark_returns
            bm_pair = (str(bm_name), [float(v) for v in bm_seq])
        return _wrap_backtest(
            _call_checked(
                self._native.backtest,
                _to_json_arg(strategy),
                initial_equity,
                periods_per_year,
                benchmark,
                bm_pair,
            )
        )

    def backtest_weights(
        self,
        name: str,
        weights: Any,
        *,
        initial_equity: float = 1_000_000.0,
        periods_per_year: float = 252.0,
        benchmark: str | None = None,
        benchmark_returns: tuple[str, Sequence[float] | Any] | None = None,
    ) -> BacktestOutcome:
        """Backtests a pre-computed (`n_periods × n_assets`) NumPy/sequence target weight matrix under linear + square-root market impact."""
        flat = _flatten_weights(weights)
        n_assets = len(self.symbols())
        expected = self.n_periods * n_assets
        if len(flat) != expected:
            raise ValidationError(
                f"custom_weights.shape: expected {expected} weights ({self.n_periods} periods * {n_assets} assets), got {len(flat)}",
                [
                    {
                        "path": "custom_weights.shape",
                        "message": f"expected {expected} weights ({self.n_periods} periods * {n_assets} assets), got {len(flat)}",
                    }
                ],
            )
        return self.backtest(
            {"type": "custom_weights", "name": name, "weights": flat},
            initial_equity=initial_equity,
            periods_per_year=periods_per_year,
            benchmark=benchmark,
            benchmark_returns=benchmark_returns,
        )

    def custom_strategy(
        self,
        name: str,
        step_fn: Callable[[BarStepContext], Sequence[float] | Any],
    ) -> dict[str, Any]:
        """Evaluates a causal step-by-step callback across `0..n_periods` with zero lookahead and returns a `StrategySpec` dict ready for `backtest`, `compare`, or `walk_forward`."""
        if not name or not name.strip():
            raise ValidationError(
                "custom_weights.name: custom strategy name cannot be empty",
                [{"path": "custom_weights.name", "message": "custom strategy name cannot be empty"}],
            )
        syms = tuple(self.symbols())
        n_assets = len(syms)
        T = self.n_periods
        raw_closes = self._native.close_prices()
        raw_rets = self._native.period_returns()
        ts_list = self._native.close_timestamps()

        if _np is not None:
            closes_2d = _as_buffer(raw_closes).reshape((T + 1, n_assets))
            rets_2d = _as_buffer(raw_rets).reshape((T, n_assets))
        else:
            closes_2d = None
            rets_2d = None

        all_weights: list[float] = []
        for t in range(T):
            if closes_2d is not None and rets_2d is not None:
                c_now = closes_2d[t]
                c_hist = closes_2d[: t + 1]
                r_hist = rets_2d[:t]
            else:
                c_now = array("d", raw_closes[t * n_assets : (t + 1) * n_assets])
                c_hist = array("d", raw_closes[: (t + 1) * n_assets])
                r_hist = array("d", raw_rets[: t * n_assets])

            ctx = BarStepContext(
                period_index=t,
                n_assets=n_assets,
                symbols=syms,
                timestamp_ns=ts_list[t],
                close_prices=c_now,
                price_history=c_hist,
                return_history=r_hist,
                _universe=self,
            )
            step_w = _flatten_weights(step_fn(ctx))
            if len(step_w) != n_assets:
                msg = f"step {t} returned {len(step_w)} weights, expected {n_assets} (one per symbol)"
                raise ValidationError(
                    f"custom_strategy.step_weights: {msg}",
                    [{"path": "custom_strategy.step_weights", "message": msg}],
                )
            all_weights.extend(step_w)

        return {"type": "custom_weights", "name": name, "weights": all_weights}

    def backtest_custom(
        self,
        name: str,
        step_fn: Callable[[BarStepContext], Sequence[float] | Any],
        *,
        initial_equity: float = 1_000_000.0,
        periods_per_year: float = 252.0,
        benchmark: str | None = None,
        benchmark_returns: tuple[str, Sequence[float] | Any] | None = None,
    ) -> BacktestOutcome:
        """Evaluates a causal step-by-step Python strategy (`step_fn(ctx) -> weights`) and backtests it under institutional costs."""
        spec = self.custom_strategy(name, step_fn)
        return self.backtest(
            spec,
            initial_equity=initial_equity,
            periods_per_year=periods_per_year,
            benchmark=benchmark,
            benchmark_returns=benchmark_returns,
        )

    def compare(
        self,
        candidates: Sequence[tuple[str, StrategySpecDict | Mapping[str, Any]]] | str,
    ) -> TournamentOutcome:
        native: NativeStrategyComparison = _call_checked(
            self._native.compare,
            _to_json_arg(candidates),
        )
        return TournamentOutcome(
            pbo=native.pbo,
            cscv=json.loads(native.cscv_json()),
            candidates=json.loads(native.candidates_json()),
            report=native.report(),
        )

    def walk_forward(
        self,
        candidates: Sequence[tuple[str, StrategySpecDict | Mapping[str, Any]]],
        *,
        train_periods: int,
        test_periods: int | None = None,
        anchored: bool = False,
    ) -> WalkForwardOutcome:
        if test_periods is None:
            mode: dict[str, Any] = {"Holdout": {"train_periods": train_periods}}
        elif anchored:
            mode = {
                "AnchoredWalkForward": {
                    "initial_train_periods": train_periods,
                    "test_periods": test_periods,
                }
            }
        else:
            mode = {
                "RollingWalkForward": {
                    "train_periods": train_periods,
                    "test_periods": test_periods,
                }
            }
        native: NativeWalkForwardRun = _call_checked(
            self._native.walk_forward,
            json.dumps(mode),
            _to_json_arg(candidates),
        )
        return WalkForwardOutcome(
            oos_sharpe=native.oos_sharpe,
            mean_is_sharpe=native.mean_is_sharpe,
            sharpe_retention_ratio=native.sharpe_retention_ratio,
            oos_equity_curve=_as_buffer(native.oos_equity_curve()),
            folds=json.loads(native.folds_json()),
            report=native.report(),
        )


class Tca:
    """Post-trade Transaction Cost Analysis (`TCA`) front door."""

    @staticmethod
    def evaluate(request: Mapping[str, Any] | str) -> dict[str, Any]:
        """Evaluates Perold 4-part Implementation Shortfall TCA directly from a request dict."""
        return evaluate_tca_json(request)

    @staticmethod
    def from_fills_csv(
        csv_text: str,
        *,
        target_qty: float | None = None,
        benchmarks: tuple[float, float, float] | None = None,
    ) -> TcaOutcome:
        return _wrap_tca(_call_checked(evaluate_fills_tca_csv, csv_text, target_qty, benchmarks))

    @staticmethod
    def from_dataframe(
        fills_table: Any,
        *,
        target_qty: float | None = None,
        benchmarks: tuple[float, float, float] | None = None,
    ) -> TcaOutcome:
        cols = (
            "fill_ns",
            "venue",
            "symbol",
            "side",
            "qty",
            "fill_price",
            "mid_at_fill",
            "mid_plus_1s",
            "fee_cash",
        )
        return Tca.from_fills_csv(
            _tabular_to_csv(fills_table, cols),
            target_qty=target_qty,
            benchmarks=benchmarks,
        )


class datasets:  # noqa: N801 - module-style namespace matching `stratyx::datasets`
    """Compiled-in zero-I/O deterministic datasets."""

    @staticmethod
    def file(name: str) -> str:
        return _call_checked(dataset_file, name)

    @staticmethod
    def l3_equity_feed() -> Feed:
        return Feed(_call_checked(NativeFeed.dataset_l3_equity))

    @staticmethod
    def l3_crypto_perp_feed() -> Feed:
        """Active 24/7 `BTCUSDT` perpetual futures Level-3 Market-By-Order session."""
        return Feed(_call_checked(NativeFeed.dataset_l3_crypto_perp))

    @staticmethod
    def l3_fx_spot_feed() -> Feed:
        """Active `EURUSD` institutional FX ECN Level-3 session (`0.1`-pip ticks)."""
        return Feed(_call_checked(NativeFeed.dataset_l3_fx_spot))

    @staticmethod
    def multi_asset_universe() -> Universe:
        return Universe(_call_checked(NativeUniverse.dataset_multi_asset))

    @staticmethod
    def multi_asset_macro_futures_universe() -> Universe:
        """Multi-product CTA futures universe (`ES`, `ZN`, `E6`, `GC`, `CL`)."""
        return Universe(_call_checked(NativeUniverse.dataset_macro_futures))

    @staticmethod
    def rates_credit_rv_universe() -> Universe:
        """Fixed-income rates & corporate credit relative-value universe (`UST2Y`, `UST10Y`, `SOFR10Y`, `CDXIG`, `IGCORP`)."""
        return Universe(_call_checked(NativeUniverse.dataset_rates_credit_rv))

    @staticmethod
    def execution_mandate() -> dict[str, Any]:
        return json.loads(_call_checked(dataset_execution_mandate_json))

    @staticmethod
    def sample_fills_tca() -> TcaOutcome:
        return _wrap_tca(_call_checked(dataset_sample_tca))


def almgren_chriss_schedule(
    initial_qty: float,
    horizon_sec: float,
    steps: int,
    volatility: float,
    temp_impact_eta: float,
    risk_aversion: float,
) -> Any:
    """Computes an Almgren-Chriss execution schedule into a `numpy.ndarray` or `array('d')`."""
    vals = _call_checked(
        _raw_almgren_chriss_schedule,
        initial_qty,
        horizon_sec,
        steps,
        volatility,
        temp_impact_eta,
        risk_aversion,
    )
    return _as_buffer(vals)


def fit_johansen(
    n_periods: int,
    n_assets: int,
    series: Sequence[float],
    *,
    ar_diff_lags: int = 1,
) -> dict[str, Any]:
    """Fits Johansen (1991) N-asset VECM cointegration and returns trace/max-eigen stats & weights."""
    raw = _call_checked(_raw_fit_johansen_json, n_periods, n_assets, list(series), ar_diff_lags)
    return json.loads(raw)


def fit_hawkes(timestamps_ns: Sequence[int]) -> dict[str, Any]:
    """Fits an exact O(N) Ozaki Maximum-Likelihood univariate exponential Hawkes process."""
    raw = _call_checked(_raw_fit_hawkes_json, [int(t) for t in timestamps_ns])
    return json.loads(raw)


def american_option_baw(
    *,
    is_call: bool,
    spot: float,
    strike: float,
    time_to_expiry_years: float,
    vol: float,
    rate: float,
    dividend_yield: float = 0.0,
) -> float:
    """Prices an American option via Barone-Adesi & Whaley (1987) quadratic approximation."""
    return float(
        _raw_american_option_baw(
            is_call,
            spot,
            strike,
            time_to_expiry_years,
            vol,
            rate,
            dividend_yield,
        )
    )


def calibrate_svi_smile(
    forward_ticks: float,
    time_to_expiry_years: float,
    strike_vol_quotes: Sequence[tuple[float, float]],
    eval_strikes: Sequence[float],
) -> Any:
    """Calibrates a standalone arbitrage-checked SVI smile and evaluates implied vols at `eval_strikes`."""
    vols = _call_checked(
        _raw_calibrate_svi_smile_vols,
        forward_ticks,
        time_to_expiry_years,
        [(float(k), float(v)) for k, v in strike_vol_quotes],
        [float(k) for k in eval_strikes],
    )
    return _as_buffer(vols)


def portfolio_risk_metrics(
    returns: Sequence[float],
    *,
    periods_per_year: float = 252.0,
    risk_free_per_period: float = 0.0,
) -> dict[str, Any]:
    """Computes Sortino, Calmar, Omega, Profit Factor, Historical VaR/CVaR, and Cornish-Fisher VaR."""
    raw = _call_checked(
        _raw_portfolio_risk_metrics_json,
        [float(r) for r in returns],
        periods_per_year,
        risk_free_per_period,
    )
    return json.loads(raw)


def evaluate_tca_json(request: Mapping[str, Any] | str) -> dict[str, Any]:
    """Evaluates Perold 4-part Implementation Shortfall TCA from a dictionary or JSON string."""
    raw = _call_checked(_raw_evaluate_tca_json, _to_json_arg(request))
    return json.loads(raw)


def render_tearsheet(summary: Mapping[str, Any] | str) -> Report:
    """Renders an 80-column blotter & self-contained HTML5 tearsheet from a summary dict or JSON."""
    return _call_checked(_raw_render_tearsheet, _to_json_arg(summary))


def strategy_templates() -> list[dict[str, Any]]:
    """Returns all 16 canonical multi-asset `Stratyx` strategy template descriptors."""
    return json.loads(_call_checked(_raw_list_strategy_templates_json))


def simulate_concentrated_amm(
    *,
    initial_spot: float = 3_500.0,
    fee_whole_bps: int = 5,
    price_lower: float = 3_200.0,
    price_upper: float = 3_800.0,
    liquidity: float = 250_000.0,
    hedge_band_token0: float = 0.5,
    signed_swaps: Sequence[float],
) -> dict[str, Any]:
    """Simulates a `Uniswap v3` concentrated-liquidity LP range with CEX perpetual delta-hedging and pathwise `LVR`."""
    raw = _call_checked(
        _raw_simulate_concentrated_amm_json,
        initial_spot,
        fee_whole_bps,
        price_lower,
        price_upper,
        liquidity,
        hedge_band_token0,
        [float(s) for s in signed_swaps],
    )
    return json.loads(raw)


def run_mft_bars_backtest(
    bars_csv_or_table: Any,
    handler: Any,
    *,
    initial_cash: float = 1_000_000.0,
    price_scale: float = 100.0,
) -> dict[str, Any]:
    """Runs an intraday multi-asset `MFT` event-driven strategy (`on_bar(ctx, bar)` + `submit_bracket`) over OHLCV bars."""
    if isinstance(bars_csv_or_table, str):
        bars_csv = bars_csv_or_table
    else:
        bar_cols = ("symbol", "open_ns", "close_ns", "open", "high", "low", "close", "volume")
        bars_csv = _tabular_to_csv(bars_csv_or_table, bar_cols)
    raw = _call_checked(
        _raw_run_mft_bars_backtest_json,
        bars_csv,
        handler,
        initial_cash,
        price_scale,
    )
    return json.loads(raw)


class Resolution:
    """Sampling resolution or information-driven bar clock for `SetupContext` subscriptions."""

    TickL3 = ("TickL3", 0)
    Second = ("Second", 1)
    Minute = ("Minute", 60)
    Hour = ("Hour", 3600)
    Daily = ("Daily", 86400)
    Monthly = ("Monthly", 2592000)

    @staticmethod
    def Tick(trades_per_bar: int) -> tuple[str, int]:
        return ("Tick", int(trades_per_bar))

    @staticmethod
    def Volume(lots_per_bar: int) -> tuple[str, int]:
        return ("Volume", int(lots_per_bar))

    @staticmethod
    def Dollar(notional_per_bar: int) -> tuple[str, int]:
        return ("Dollar", int(notional_per_bar))

    @staticmethod
    def DollarImbalance(threshold_usd: int) -> tuple[str, int]:
        return ("DollarImbalance", int(threshold_usd))

    @staticmethod
    def VolumeImbalance(threshold_lots: int) -> tuple[str, int]:
        return ("VolumeImbalance", int(threshold_lots))


class QueueModel(str, Enum):
    """Level-3 passive limit-order queue priority model."""

    ExactL3Fifo = "ExactL3Fifo"
    PowerLawFifo = "PowerLawFifo"
    ProRata = "ProRata"
    PessimisticTail = "PessimisticTail"


class AccountType:
    """Vendor-neutral account collateral and margining regime."""

    Cash = ("Cash", 1.0)
    PortfolioMargin = ("PortfolioMargin", 6.0)

    @staticmethod
    def CrossMargin(max_leverage: float = 5.0) -> tuple[str, float]:
        return ("CrossMargin", float(max_leverage))


class ExecutionModel:
    """Vendor-neutral execution, fee/rebate, margin, and wire-latency model."""

    def __init__(
        self,
        account: Any = AccountType.PortfolioMargin,
        maker_bps: float = -0.2,
        taker_bps: float = 1.0,
        latency_us: int = 50,
        queue_model: QueueModel = QueueModel.PowerLawFifo,
    ) -> None:
        self.account = account
        self.maker_bps = float(maker_bps)
        self.taker_bps = float(taker_bps)
        self.latency_us_val = int(latency_us)
        self.queue = queue_model

    @staticmethod
    def cash() -> ExecutionModel:
        return ExecutionModel(AccountType.Cash, maker_bps=0.0, taker_bps=1.5)

    @staticmethod
    def cross_margin(max_leverage: float = 5.0) -> ExecutionModel:
        return ExecutionModel(AccountType.CrossMargin(max_leverage), maker_bps=-0.2, taker_bps=1.0)

    @staticmethod
    def portfolio_margin() -> ExecutionModel:
        return ExecutionModel(AccountType.PortfolioMargin, maker_bps=-0.2, taker_bps=1.0)

    def fees_bps(self, maker_bps: float, taker_bps: float) -> ExecutionModel:
        self.maker_bps = float(maker_bps)
        self.taker_bps = float(taker_bps)
        return self

    def latency_us(self, latency_us: int) -> ExecutionModel:
        self.latency_us_val = int(latency_us)
        return self

    def queue_model(self, queue_model: QueueModel) -> ExecutionModel:
        self.queue = queue_model
        return self


class RiskLimits:
    """Synchronous pre-trade risk limits for unified `Strategy` scripts."""

    def __init__(
        self,
        max_position_pct: float = 1.0,
        max_order_lots: int = 5_000,
        max_position_lots: int = 25_000,
        max_drawdown_pct: float = 15.0,
        price_collar_bps: float = 300.0,
    ) -> None:
        self.max_position_pct = float(max_position_pct)
        self.max_order_lots = int(max_order_lots)
        self.max_position_lots = int(max_position_lots)
        self.max_drawdown_pct = float(max_drawdown_pct)
        self.price_collar_bps = float(price_collar_bps)


class Execution(str, Enum):
    """Child-order execution and market-impact slicing style."""

    Market = "Market"
    PostOnlyPeg = "PostOnlyPeg"
    Twap = "Twap"
    Vwap = "Vwap"
    AlmgrenChriss = "AlmgrenChriss"
    ObizhaevaWang = "ObizhaevaWang"


class Optimizer(str, Enum):
    """Cross-sectional portfolio construction solver."""

    EqualWeight = "EqualWeight"
    InverseVol = "InverseVol"
    RiskParity = "RiskParity"
    MinVariance = "MinVariance"
    MaxSharpe = "MaxSharpe"
    Hrp = "Hrp"


class Covariance(str, Enum):
    """Covariance matrix estimation and random-matrix denoising method."""

    Sample = "Sample"
    Ewma = "Ewma"
    LedoitWolf = "LedoitWolf"
    Denoised = "Denoised"


class MlModelSpec:
    """Configuration for a rolling purged walk-forward machine-learning alpha regressor."""

    def __init__(
        self,
        features: Sequence[str],
        target_horizon_bars: int = 5,
        train_window_bars: int = 120,
        retrain_every_bars: int = 25,
        purge_embargo_bars: int = 5,
    ) -> None:
        self.features = [str(f) for f in features]
        self.target_horizon_bars = int(target_horizon_bars)
        self.train_window_bars = int(train_window_bars)
        self.retrain_every_bars = int(retrain_every_bars)
        self.purge_embargo_bars = int(purge_embargo_bars)

    @staticmethod
    def walk_forward_ridge_gbdt(
        features: Sequence[str],
        target_horizon_bars: int = 5,
        train_window_bars: int = 120,
        retrain_every_bars: int = 25,
        purge_embargo_bars: int = 5,
    ) -> MlModelSpec:
        return MlModelSpec(
            features=features,
            target_horizon_bars=target_horizon_bars,
            train_window_bars=train_window_bars,
            retrain_every_bars=retrain_every_bars,
            purge_embargo_bars=purge_embargo_bars,
        )


@dataclass(frozen=True)
class ScriptBacktestRun(_OutcomeDisplayMixin):
    """Completed unified `Strategy` script backtest outcome with 45-metric tearsheet & blotter."""

    final_equity: float
    total_return_pct: float
    sharpe_ratio: float
    max_drawdown_pct: float
    results: dict[str, Any]
    report: Report


class Runner:
    """Executes unified `Strategy` (`initialize` + `on_data`) scripts inside the Rust engine."""

    @staticmethod
    def backtest(strategy: Any, *, name: str | None = None) -> ScriptBacktestRun:
        native: NativeScriptBacktestRun = _call_checked(_raw_run_strategy_script, strategy, name)
        return ScriptBacktestRun(
            final_equity=native.final_equity,
            total_return_pct=native.total_return_pct,
            sharpe_ratio=native.sharpe_ratio,
            max_drawdown_pct=native.max_drawdown_pct,
            results=json.loads(native.results_json()),
            report=native.report(),
        )


__version__: str = version()

__all__ = [
    "__version__",
    "AccountType",
    "BacktestOutcome",
    "BarEvent",
    "BarRecord",
    "BarStepContext",
    "BasketExecutionOutcome",
    "Bbo",
    "BboQuote",
    "BollingerIndicator",
    "CoarseAsset",
    "Covariance",
    "CscvPboDict",
    "DataSlice",
    "ExecMethod",
    "ExecMethodDict",
    "Execution",
    "ExecutionModel",
    "ExecutionOutcome",
    "Feed",
    "FineFundamental",
    "KalmanSpreadIndicator",
    "MftContext",
    "MlModelIndicator",
    "MlModelSpec",
    "Optimizer",
    "OrderMandate",
    "OrderMandateDict",
    "QueueModel",
    "ReplayContext",
    "ReplayOutcome",
    "Report",
    "Resolution",
    "RiskLimits",
    "RiskPolicy",
    "RiskPolicyDict",
    "Runner",
    "ScalarIndicator",
    "ScriptBacktestRun",
    "SetupContext",
    "Strategy",
    "StrategySpecDict",
    "SviSurfaceIndicator",
    "SymbolHandle",
    "Tca",
    "TcaBreakdownDict",
    "TcaOutcome",
    "TournamentOutcome",
    "TradeContext",
    "Universe",
    "ValidationError",
    "ValidationIssueDict",
    "VenueScorecardDict",
    "WalkForwardOutcome",
    "almgren_chriss_schedule",
    "american_option_baw",
    "calibrate_svi_smile",
    "datasets",
    "evaluate_tca_json",
    "fit_hawkes",
    "fit_johansen",
    "portfolio_risk_metrics",
    "render_tearsheet",
    "run_mft_bars_backtest",
    "set_show_handler",
    "show_html",
    "simulate_concentrated_amm",
    "strategy_templates",
    "version",
]
