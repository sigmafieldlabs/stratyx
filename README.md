<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/sigmafieldlabs/stratyx/main/docs/assets/stratyx-logo-dark.png">
  <img src="https://raw.githubusercontent.com/sigmafieldlabs/stratyx/main/docs/assets/stratyx-logo.png" alt="Stratyx" width="420">
</picture>

[![CI](https://github.com/sigmafieldlabs/stratyx/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/sigmafieldlabs/stratyx/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/stratyx)](https://crates.io/crates/stratyx)
[![docs.rs](https://img.shields.io/docsrs/stratyx)](https://docs.rs/stratyx)
[![PyPI](https://img.shields.io/pypi/v/stratyx)](https://pypi.org/project/stratyx/)
[![npm](https://img.shields.io/npm/v/stratyx)](https://www.npmjs.com/package/stratyx)
[![Licence](https://img.shields.io/badge/licence-MIT%20OR%20Apache--2.0-blue)](#contributing-and-licence)
[![Rust 1.88+](https://img.shields.io/badge/rust-1.88%2B-orange)](https://www.rust-lang.org)
[![Homepage](https://img.shields.io/badge/homepage-sigmafield.app-0b7a75)](https://sigmafield.app/libraries/stratyx)

Stratyx is an institutional algorithmic trading and market-microstructure engine
written in Rust, with bindings for Python and JavaScript. It replays Level-3
order books at nanosecond resolution with queue-position depletion and wire
latency, solves single-asset and coupled cross-impact basket execution mandates,
prices and quotes spot, perpetual, listed options, and concentrated-liquidity
AMM markets, runs multi-asset backtest tournaments with walk-forward and
backtest-overfitting diagnostics, attributes post-trade implementation shortfall
across venues, and supervises live paper and production sessions behind a
regulatory pre-trade risk firewall.

| Language | Package | Install |
| --- | --- | --- |
| Rust | [`stratyx`](https://crates.io/crates/stratyx) | `cargo add stratyx` |
| Python 3.10+ | [`stratyx`](https://pypi.org/project/stratyx/) | `pip install stratyx` |
| JavaScript and TypeScript | [`stratyx`](https://www.npmjs.com/package/stratyx) | `npm install stratyx` |

**Sample reports**, built by the programs below from the bundled datasets:
[backtest](https://sigmafieldlabs.github.io/stratyx/reports/backtest.html) ·
[l3-backtest](https://sigmafieldlabs.github.io/stratyx/reports/l3-backtest.html) ·
[tournament](https://sigmafieldlabs.github.io/stratyx/reports/tournament.html) ·
[walk-forward](https://sigmafieldlabs.github.io/stratyx/reports/walk-forward.html) ·
[execution](https://sigmafieldlabs.github.io/stratyx/reports/execution.html) ·
[tca](https://sigmafieldlabs.github.io/stratyx/reports/tca.html)

## L3 market making and microstructure simulation

Replay a Level-3 Market-By-Order (`MBO`) feed through a queue-position-aware
matching simulator under SEC Rule 15c3-5 and MiFID II RTS 6/9 pre-trade risk
limits. Passive quotes join the exact back of the tick queue, advance as ahead
liquidity cancels or executes, experience asymmetric outbound/inbound wire
jitter, and handle realistic in-flight `CancelReject` latency races.

```rust
//! Queue-aware L3 Avellaneda-Stoikov market-making replay under a regulatory
//! pre-trade risk policy (`cargo run -p stratyx --example l3_market_making`).

use stratyx::prelude::*;

fn main() -> Result<()> {
    let feed = datasets::l3_equity_feed()?;

    let strategy = StrategySpec::avellaneda_stoikov()
        .risk_aversion(0.05)
        .order_intensity(1.2)
        .volatility_ticks(2.0)
        .horizon_sec(30.0)
        .quote_lots(20)
        .max_inventory_lots(200)
        .hysteresis_ticks(1)
        .build()?;

    let risk = RiskPolicy::builder()
        .max_order_lots(250)
        .max_position_lots(1_000)
        .price_collar_whole_bps(150)
        .max_drawdown_cash(50_000.0)
        .max_otr(20.0)
        .build()?;

    let run = feed.replay(strategy).risk_policy(risk).build()?;
    run.show()?;
    Ok(())
}
```

<a href="https://sigmafieldlabs.github.io/stratyx/reports/l3-backtest.html"><img src="https://sigmafieldlabs.github.io/stratyx/images/l3-backtest-light.png" alt="The event-driven L3 strategy backtest tearsheet: decomposed spread capture vs. inventory drift vs. maker rebates, BBO midprice, inventory collars, FIFO round-trip stats, and chronological fill blotter" width="760"></a>

Every workflow returns a typed run carrying both underlying trajectories
(`run.results`) and a presentation-ready `Report` (`run.report`):
`println!("{run}")` prints a deterministic 80-column desk blotter,
`run.to_html()` emits a self-contained HTML5 tearsheet with light/dark inline
SVG charts, and `run.show()` dispatches the page to any registered display
handler. Invalid external inputs return a multi-issue `ValidationReport` listing
every offending field path at once.

<details>
<summary>L3 MBO CSV, framed Databento DBN / Zstandard, and Apache Parquet feeds</summary>

`Feed` ingests human-readable L3 MBO CSV streams, raw 48-byte MBO records,
framed `Databento DBN v2` streams (`.dbn` and `.dbn.zst` across `Mbo`, `Mbp1`,
`Mbp10`, `Trades`, and `Ohlcv`), and Snappy/Zstandard Apache `Parquet` tables:

```csv
ts_ns,action,symbol,order_id,side,price,qty
1000000,add,AAPL,101,Buy,185.00,120
1010000,add,AAPL,102,Sell,185.04,120
1150000,execute,AAPL,101,Sell,185.00,150
1250000,add,AAPL,105,Buy,185.01,100
1900000,cancel,AAPL,103,Buy,184.99,50
```

`feed.resample(BarSpec::Volume { lots_per_bar: LotQty(250) })` aggregates trade
prints into `Time`, `Tick`, `Volume`, `Dollar`, or López de Prado information
(`Imbalance` and `Run`) bars, while `feed.replay_custom("My Strategy", &mut custom_strategy)`
runs any user-authored Rust `Strategy` implementation in closed loop against the
same nanosecond L3 queue simulator and produces a full `ReplayRun` tearsheet.

</details>

## Optimal execution, cross-impact baskets and smart order routing

Compare classical and transient-resilience agency execution algorithms on a
single-asset parent mandate, or solve the coupled matrix Euler–Lagrange boundary
value problem $\mathbf{H}\ddot{\mathbf{x}} = \lambda \boldsymbol{\Sigma}\mathbf{x}$
across a correlated basket—capturing spontaneous interior cross-hedging in a
liquid ETF while unwinding an illiquid single-stock leg:

```rust
//! Agency execution efficient frontier and coupled multi-asset cross-impact
//! Almgren-Chriss basket liquidation (`cargo run -p stratyx --example execution_and_sor`).

use stratyx::execution::MultiAssetAcSpec;
use stratyx::prelude::*;

fn main() -> Result<()> {
    let feed = datasets::l3_equity_feed()?;
    let mandate = OrderMandate::buy("AAPL", 50_000.0)
        .horizon(30.0, 10)
        .arrival_price(185.00)
        .volatility_per_min(0.14)
        .impact(2.5e-5, 5.0e-6)
        .build()?;

    let frontier = feed.compare_execution(
        &mandate,
        &[
            ExecMethod::Twap,
            ExecMethod::Vwap { u_shape_curvature: 1.2 },
            ExecMethod::AlmgrenChriss { risk_aversion_lambda: 1e-4, alpha_drift: 0.0 },
            ExecMethod::ObizhaevaWang { resilience_rho: 0.15 },
        ],
    )?;
    frontier.show()?;

    let basket = OrderMandate::solve_basket(
        &["NVDA", "SPY"],
        &MultiAssetAcSpec {
            initial_quantities: vec![10_000.0, 0.0],
            horizon_sec: 1_800.0,
            steps: 10,
            risk_aversion: 1e-4,
            temp_impact_matrix: vec![0.05, 0.0, 0.0, 0.0005],
            perm_impact_matrix: None,
            covariance_matrix: vec![0.040, 0.036, 0.036, 0.040],
        },
    )?;
    basket.show()?;
    Ok(())
}
```

At child-order dispatch time, `SmartOrderRouter` sweeps midpoint Dark pools
(respecting Minimum Acceptable Quantity `MAQ` gates), Inverted maker-rebate
venues, and Lit taker books by fee-, rebate-, toxicity-, and queue-adjusted
effective price.

## Multi-asset alpha tournaments, walk-forward validation and TCA

Evaluate statistical-arbitrage, systematic macro, Point-in-Time (`known_at_ns`)
fundamental factor, and 5-stage modular pipeline strategies on a common
multi-asset universe, auditing selection bias with Bailey and López de Prado's
Deflated Sharpe Ratio (`DSR`), Combinatorially Symmetric Cross-Validation
(`CSCV / PBO`), and zero-lookahead rolling walk-forward validation, then
attributing realized fills with Perold's 4-part Implementation Shortfall and
MiFID II venue scorecards:

```rust
//! Multi-strategy DSR & CSCV/PBO tournament, rolling walk-forward validation,
//! and post-trade TCA (`cargo run -p stratyx --example alpha_tournament`).

use stratyx::prelude::*;
use stratyx::sim::ValidationSplitMode;
use stratyx::strategy::ModularStrategyPipeline;

fn main() -> Result<()> {
    let universe = datasets::multi_asset_universe()?;
    let backtest = universe
        .backtest(StrategySpec::trend_carry().lookback_bars(20).build()?)
        .benchmark("SPY")
        .build()?;
    backtest.show()?;

    let candidates = [
        ("Kalman Pairs", StrategySpec::kalman_pairs().build()?),
        ("Johansen VECM", StrategySpec::johansen_basket(25, 1.5, 0.3, 1.0)?),
        ("TSMOM + Carry", StrategySpec::trend_carry().lookback_bars(20).build()?),
        ("PIT EPS L/S", StrategySpec::pit_factor("eps", 0.25, 1.0)?),
        ("5-Stage Pipeline", StrategySpec::modular_pipeline(15, ModularStrategyPipeline::default())?),
    ];

    let tournament = universe.compare(&candidates)?;
    tournament.show()?;

    let walk_forward = universe.walk_forward(
        ValidationSplitMode::RollingWalkForward { train_periods: 252, test_periods: 126 },
        &candidates,
    )?;
    walk_forward.show()?;

    let tca = Tca::from_fills_csv(datasets::file("multi_venue_fills.csv")?)?.build()?;
    tca.show()?;
    Ok(())
}
```

<a href="https://sigmafieldlabs.github.io/stratyx/reports/backtest.html"><img src="https://sigmafieldlabs.github.io/stratyx/images/backtest-light.png" alt="The quantitative multi-asset strategy backtest tearsheet: 45+ metric Net/Gross/SPY scorecard, linear and log cumulative growth, 4-part Gross-to-Net friction bridge, Top-5 drawdowns, rolling Sharpe/volatility/beta, monthly returns heatmap, tail-VaR histogram, signed L/S exposure, dynamic weight strip, and per-asset attribution" width="760"></a>

<details>
<summary>Point-in-Time fundamentals and post-trade multi-venue fill blotters</summary>

`Universe` aligns OHLCV bars with `known_at_ns`-gated fundamental filings so no
future restatement or earnings release can leak backward into historical
cross-sectional signals:

```csv
symbol,period_end_ns,known_at_ns,metric,value
AAPL,5,8,eps,2.40
MSFT,5,8,eps,2.95
NVDA,5,8,eps,3.60
SPY,5,8,eps,1.80
```

`Tca::from_fills_csv` attributes venue toxicity, realized vs. effective spread
capture, explicit fees/rebates, and adverse-selection markouts from fill logs:

```csv
fill_ns,venue,symbol,side,qty,fill_price,mid_at_fill,mid_plus_1s,fee_cash
1000000000,IEX_DARK,AAPL,Buy,1200,185.020,185.025,185.035,1.20
1050000000,EDGX_INV,AAPL,Buy,1500,185.030,185.025,185.040,-4.15
1120000000,NASDAQ,AAPL,Buy,1800,185.040,185.030,185.045,9.90
```

</details>

## Custom strategies (event-driven L3 and multi-asset vector)

Author proprietary microstructure logic by implementing `Strategy` (`on_book_top`,
`on_trade`, `on_bar`, `on_fill`) and replaying it inside the exact L3 FIFO queue
simulator via `feed.replay_custom(...)`, or express multi-asset cross-sectional
alphas via a zero-lookahead causal `BarStepContext` (`universe.custom_strategy`)
or pre-computed weight matrix (`universe.backtest_weights`) that plugs directly
into `universe.compare` (`DSR` & `CSCV / PBO`) and `universe.walk_forward`:

```rust
//! Custom event-driven L3 strategy and causal multi-asset strategy tournament
//! (`cargo run -p stratyx --example custom_strategies`).

use stratyx::book::{OrderFlags, TopOfBook};
use stratyx::prelude::*;
use stratyx::strategy::{OrderCommand, Strategy, StrategyContext};

struct ImbalanceMaker {
    symbol: SymbolId,
}

impl Strategy for ImbalanceMaker {
    fn on_book_top<C: StrategyContext>(&mut self, ctx: &mut C, _sym: SymbolId, bbo: TopOfBook) {
        ctx.submit_command(OrderCommand::CancelAll { symbol: Some(self.symbol) });
        if bbo.queue_imbalance() > -0.35 {
            ctx.submit_command(OrderCommand::Submit {
                venue: VenueId(1),
                symbol: self.symbol,
                side: Side::Buy,
                order_type: OrderType::Limit { limit_price: bbo.bid.price },
                qty: LotQty(20),
                tif: TimeInForce::Gtc,
                flags: OrderFlags { post_only: true, post_only_slide: true, display_qty: None },
            });
        }
    }
}

fn main() -> Result<()> {
    let feed = datasets::l3_equity_feed()?;
    let mut maker = ImbalanceMaker { symbol: feed.symbol() };
    let l3_run = feed.replay_custom("Custom Imbalance Maker", &mut maker).build()?;
    l3_run.show()?;

    let universe = datasets::multi_asset_universe()?;
    let custom_alpha = universe.custom_strategy("PIT Value + Reversal", |ctx| {
        let n = ctx.n_assets();
        ctx.symbols()
            .iter()
            .enumerate()
            .map(|(i, &sym)| {
                let eps = ctx.fundamental(sym, "eps").unwrap_or(0.0);
                (eps / ctx.close_prices()[i].max(1.0)) / (n as f64)
            })
            .collect()
    })?;

    let tournament = universe.compare(&[
        ("Custom PIT + Reversal", custom_alpha),
        ("Kalman Pairs", StrategySpec::kalman_pairs().build()?),
        ("Johansen VECM", StrategySpec::johansen_basket(14, 1.5, 0.3, 1.0)?),
    ])?;
    tournament.show()?;
    Ok(())
}
```

## Venue connectors, wire protocols and live OEMS

Stratyx ships 8 public, auditable Bring-Your-Own-Key (`BYOK`) market-data and
execution adapters behind uniform `MarketDataFeed` and `ExecutionGateway` traits,
paired with an in-memory L3 `PaperVenueGateway` so the exact same `LiveEngineRunner`
supervises local simulation, brokerage paper/testnet sessions, and live capital
behind SEC Rule 15c3-5 / MiFID II RTS 6/9 pre-trade risk gates:

| Connector / Protocol | Asset Classes | Wire & Signing Stack |
| --- | --- | --- |
| `Databento` | US Equities, Futures, Options | Framed `DBN v2` / `.dbn.zst` (`MBO`, `MBP-1/10`, `Trades`, `OHLCV`) + `CRAM` `SHA-256` |
| `Alpaca` | US Equities & Crypto Spot | WebSocket `v2` (`SIP`/`IEX`) + REST `v2` orders (`APCA-API-KEY-ID`) |
| `Interactive Brokers` | Global Equities, Futures, Options, FX | Client Portal / TWS WebSocket + `OCO` / `Bracket` (`OTOCO`) groups |
| `Binance` | Crypto Spot, `USD-M` & `COIN-M` Perps | WebSocket `@depthUpdate` (`U`/`u` snapshot-delta sync) + `HMAC-SHA256` |
| `Deribit` | Crypto Options & Perpetuals | JSON-RPC 2.0 WebSocket + Mass-Quote Protection (`MMP`) & `Cancel-On-Disconnect` |
| `Hyperliquid` | On-chain Perpetuals & Spot CLOB | L1 WebSocket book/fills + native `secp256k1` `EIP-712` typed-data signing |
| `Alloy EVM / Uniswap v3` | DeFi Concentrated-Liquidity AMMs | JSON-RPC `eth_call` / `eth_sendRawTransaction` + `RLP` `EIP-1559` Type-2 signing |
| `FIX 4.2 / 4.4` + `ITCH` / `SBE` | Institutional Direct Market Access | Stack `FIX` (`Logon`/`Heartbeat`/`ResendRequest`), `NASDAQ ITCH 5.0`, `CME MDP 3.0` |

<details>
<summary>Deploying to paper and live BYOK venues (`cargo run -p stratyx --example live_paper_oems`)</summary>

`LiveEngineRunner` reconciles startup venue positions into both the accounting
ledger and `OmsManager`, enforces `PreTradeRiskLimits`, MiFID II `OtrThrottle`,
Knight-Capital `DuplicateLoopGuard`, and token-bucket rate limits on every
outbound order, and streams checksummed `STRX` binary audit journals. Swap
`PaperVenueGateway` for any live `stratyx::adapters` connector (such as
`BinanceAdapter` over `TokioWsTransport`) without touching strategy or risk code:

```rust
use stratyx::adapters::{AdapterEndpointConfig, binance::BinanceAdapter, LoopbackWireTransport};
use stratyx::live::{LiveEngineRunner, LiveSessionConfig, PaperVenueGateway};
use stratyx::prelude::*;

let sym = SymbolId::new("BTCUSDT")?;

// Paper / deterministic L3 simulation gateway:
let paper_feed = PaperVenueGateway::new(VenueId(201), sym, MatchingAlgorithm::PriceTimeFifo)?;
let paper_exec = PaperVenueGateway::new(VenueId(201), sym, MatchingAlgorithm::PriceTimeFifo)?;

// Or BYOK exchange connector (pass TokioWsTransport::connect(...) in async live sessions):
let binance_cfg = AdapterEndpointConfig::paper("binance", "wss://testnet.binancefuture.com/ws");
let _binance_gw = BinanceAdapter::new(
    binance_cfg,
    LoopbackWireTransport::default(),
    TickScale::standard_decimals(2)?,
    1_000.0,
);

let mut runner = LiveEngineRunner::new(paper_feed, paper_exec, session_cfg, UnixNanos(0))?;
runner.reconcile_startup_positions(&[(sym, Side::Buy, 2.0, 640.0)], UnixNanos(500))?;
let step = runner.step_once(UnixNanos(1_000))?;
```

</details>

## Performance, latency and zero-allocation benchmarks

Every steady-state order-book, matching-engine, wire-codec, microstructure-signal,
quoter, and pre-trade risk-gate hot path is audited in CI by a thread-isolated
`GlobalAlloc` counter ([tools/alloc-audit](tools/alloc-audit)) asserting **`0`
dynamic heap allocations per tick**, while all published crates enforce
`unsafe_code = "forbid"`.

Single-threaded Criterion (`bench` profile, `rustc 1.93`, Apple M2):

| Benchmark | Median (`p50`) | `p99` | Single-Core Throughput | Hot-Path Heap Allocs |
| --- | :---: | :---: | :---: | :---: |
| `CME MDP 3.0 SBE` zero-copy decode (`BookEvent`) | `4.0 ns` | `5.0 ns` | `~248M msgs/s` | `0` |
| `MoldUDP64` + `NASDAQ ITCH 5.0` decode (`BookEvent`) | `7.2 ns` | `8.7 ns` | `~138M msgs/s` | `0` |
| `L3SlabBook` add + BBO + cancel (`128` L3 ops) | `871 ns` (`6.8 ns/op`) | `1.44 µs` | `~147M L3 ops/s` | `0` |
| Price-time `FIFO` 8-level book sweep (`200` lots) | `271 ns` | `536 ns` | `~3.69M sweeps/s` | `0` |
| Contingent trailing-stop ratchet + trigger fill | `270 ns` | `342 ns` | `~3.71M triggers/s` | `0` |
| **In-memory Tick-to-Trade** (`ITCH 5.0` bytes → `L3SlabBook` → `Hawkes` + `Kalman` + `Avellaneda–Stoikov` → `PreTradeRiskGate` → stack `FIX 4.4` bytes) | **`205 ns`** | **`264 ns`** | **`~4.87M cycles/s`** | **`0`** |
| Closed-form `Almgren–Chriss` schedule (`50` slices) | `689 ns` | `779 ns` | `~1.45M solves/s` | `1` (`Vec<f64>`) |
| Closed-loop reactive L3 MBO session (`610` events, wire latency + exact FIFO queue) | `697 µs` (`1.14 µs/ev`) | `932 µs` | `~875K L3 events/s` | Pre-sized arena |
| Multi-asset vector sweep (`24` trials × `252 × 8` bars + $\sqrt{Q/\text{ADV}}$ impact) | `58.9 µs` | `82.7 µs` | `~407K backtests/s` (`~821M` bar-steps/s) | Vectorized batch |
| Rolling walk-forward OOS audit (`24` trials, `252 × 8` universe) | `428 µs` | `502 µs` | `~2,340 audits/s` | Vectorized batch |

Reproduce on your own hardware:

```sh
cargo test -p stratyx-alloc-audit
cargo bench -p stratyx --bench tick_to_trade
cargo bench -p stratyx-book --bench orderbook
cargo bench -p stratyx-sim --bench sweep
```

## What is included

**Order books, matching engines and exchange rules**

- 65,536-tick hierarchical bitmap and intrusive `OrderSlab` Level-3 book
  (`L3SlabBook`, $O(1)$ best-bid/ask, add, cancel, and FIFO queue tracking),
  `L2PriceBook`, cross-venue `ConsolidatedBook`, and `ContingentOrderBook`
  (`StopMarket`, `StopLimit`, `TrailingStop`, `MIT`, `LIT`, `GTD` expiry, and
  `Post-Only` 1-tick `Price-to-Comply` sliding)
- Price-time `FIFO` and `CME` `Pro-Rata + Top-Order` matching with `Limit`,
  `Market`, `IOC`, `FOK`, `Iceberg`, `MidpointPeg`/`PrimaryPeg`, and Self-Trade
  Prevention (`CancelNewest`, `CancelOldest`, `CancelBoth`, `DecrementAndCancel`),
  opening/closing `CallAuction` uncrossing, and `Uniswap v2` / concentrated
  `Uniswap v3/v4` tick-bitmap AMM pools with analytical and realized `LVR`
- Rule-backed exchange session calendars (`NYSE`, `CME Globex`, `Eurex/Xetra`,
  `LSE`, `FX 24x5`, `Crypto 24x7` with DST, Good Friday, NYSE holidays, and
  early closes), SEC `LULD` price bands, and `Reg SHO Rule 201` short-sale
  circuit-breaker validation

**Market data, wire protocols and causal storage**

- 9 streaming bar clocks (`Time`, `Tick`, `Volume`, `Dollar`, `TickImbalance`,
  `VolumeImbalance`, `DollarImbalance`, `TickRun`, `VolumeRun`), split/dividend
  corporate-action adjusters, `known_at_ns`-gated Point-in-Time fundamentals,
  continuous futures rolls (`PanamaCanal`, `ProportionalRatio`, `OpenInterest`),
  and partitioned `DataCatalog` with lazy $O(\log K)$ causal `k`-way heap replay
- Framed `Databento DBN v2` (`.dbn` and Zstandard `.dbn.zst` across `Mbo`,
  `Mbp1`, `Mbp10`, `Trades`, and `Ohlcv`) and Apache `Arrow` / `Parquet` readers
  and writers (`bars`, `trades`, `book_events`, `fills`)
- Zero-copy `MoldUDP64` / `NASDAQ ITCH 5.0`, `CME SBE` `MDP 3.0`, stack-encoded
  `FIX 4.2/4.4` with full logon/heartbeat/gap-fill `FixSessionState`, checksummed
  `STRX` binary event journals, and $O(1)$ log-linear HDR latency histograms

**Signals, econometrics and embedded machine learning**

- Multi-level Order Flow Imbalance (`OFI`), `VAMP` micro-price, BBO queue
  imbalance, online `KyleLambda`, `Roll` effective spread, `VPIN`, multivariate
  exponential `HawkesIntensity` plus exact Ozaki $O(N)$ `fit_hawkes_mle`
  calibration, irregular-$\Delta t$ EWMA, Hayashi–Yoshida asynchronous
  covariance, `CUSUM` structural breaks, and fractional differentiation
- Stack-allocated Joseph-form `KalmanPairFilter`, Ornstein–Uhlenbeck MLE +
  half-life, full `Johansen` ($N \ge 2$) VECM trace/max-eigenvalue
  cointegration solver, cyclic-Jacobi `PCA` eigen-portfolios, and cross-sectional
  winsorize / z-score / sector- & beta-neutralization pipelines
- Zero-GIL embedded `GbdtEnsemble`, causal `Conv1d` `NeuralSequenceModel`
  (`TCN`/`DeepLOB`), pure-Rust `tract-onnx` `OnnxModel` inference, and
  action-shielded reinforcement-learning policy wrappers

**Agency execution, smart order routing and pre-trade risk**

- Closed-form `Almgren–Chriss` ($\sinh/\cosh$ and short-term alpha tilt),
  coupled Multi-Asset Cross-Impact Matrix `Almgren–Chriss`, `Obizhaeva–Wang`
  transient-resilience schedules, `TWAP`, intraday U-shape `VWAP`, bounded
  `POV`, multi-leg spread execution with dynamic orphan leg-up recovery,
  Cartea–Jaimungal tactical pegging, and Dark (`MAQ`) / Inverted / Lit
  `SmartOrderRouter`
- Deterministic `OrderState` state machine, `OTO` / `OCO` / `Bracket` (`OTOCO`)
  `OmsManager`, multi-currency `CashBook` with FX conversion and overnight carry,
  `FIFO` / `LIFO` / `AverageCost` `AccountLedger` with perpetual funding and
  options Greeks, `Reg-T`, 16-scenario `SPAN`, and tiered crypto perpetual
  margin engines, and `OCC` option expiration, auto-exercise, physical share
  assignment, and pin-risk alerts
- SEC Rule 15c3-5 and MiFID II RTS 6/9 pre-trade risk firewall
  (`PreTradeRiskGate`, `OtrThrottle`, Knight-Capital `DuplicateLoopGuard`,
  spoofing/wash-trade `MarketAbuseSurveillance`, and atomic `KillSwitch`)

**Market making, derivatives, DeFi AMMs and modular strategies**

- `Avellaneda–Stoikov` and closed-form `GLFT` inventory-skew quoters with
  quote-flicker hysteresis and multi-asset ETF lead-lag beta offsets
- Standalone Gatheral Raw-`SVI` option-chain smile calibration, `Black-76` and
  American `Barone-Adesi-Whaley` pricers and Greeks, vega-skewed surface
  quoting, Mass-Quote Protection (`MMP`), Whalley–Wilmott utility delta-hedging
  bands, and `Uniswap v3` LP + CEX perpetual funding-aware delta hedgers
- 5-stage `ModularStrategyPipeline`
  (`UniverseFilter -> AlphaInsight -> PortfolioConstruction -> ExecutionSlicing -> RiskOverlay`)
  plus zero-copy `PortfolioTargetSource` and `VolSurfaceSource` trait ports for
  composing with external portfolio and derivatives engines

**Simulation, walk-forward validation, TCA and live OEMS**

- Multi-core `Rayon` `MultiAssetVectorBacktest`, closed-loop single-venue
  `L3ReplaySimulator`, reactive $M$-venue $\times$ $K$-symbol
  `MultiVenueSimulator` with per-venue geographic latency matrices, and
  `Holdout` / `RollingWalkForward` / `AnchoredWalkForward` validation
- Pre-trade square-root impact calibration, Perold 4-part Implementation
  Shortfall waterfalls, $O(1)$ `StreamingMarkoutWheel`, MiFID II venue
  scorecards, A/B routing power, Pearson/Spearman `RankIC` decay, Purged and
  Embargoed K-Fold CV, `PSR`, `DSR`, `CSCV / PBO`, `PortfolioRiskMetrics`
  (`Sortino`, `Calmar`, `Omega`, `TailRatio`, `95%`/`99%` `VaR`/`CVaR`,
  4-moment `Cornish-Fisher VaR`), and `CPPI` drawdown control
- Lock-free `crossbeam` `SpscEventBus`, atomic `LatestSnapshotCell`, A/B
  arbitration, `SnapshotDeltaSynchronizer`, `TradingState` (`Enabled`,
  `ReduceOnly`, `Disabled`), multiplexed `ExchangeRouter`, `PaperVenueGateway`,
  `LiveEngineRunner` with causal `AuditTick` streaming, `HMAC-SHA256` and
  `secp256k1` `EIP-712` / `EIP-1559` signing, `tokio-tungstenite` WebSocket and
  `reqwest` REST transports, and 8 BYOK venue adapters (`Databento`, `Alpaca`,
  `IBKR`, `Binance`, `Deribit`, `Hyperliquid`, `Alloy EVM / Uniswap v3`, `FIX`)

Beneath the practitioner front door, explicit engine submodules
(`stratyx::{core, book, wire, data, signals, oms, execution, strategy, sim, analytics, reports, live, adapters}`)
expose every low-latency building block directly. Native builds enable multi-core
`Rayon`, Apache `Arrow`/`Parquet` + `Zstandard`, `tract-onnx`, and async `Tokio`
networking by default, while `default-features = false` compiles all 12 core
computational crates cleanly to `wasm32-unknown-unknown` with `unsafe_code = "forbid"`
and `GlobalAlloc`-certified zero steady-state hot-path heap allocations.

## Documentation

[Rust API (`docs.rs`)](https://docs.rs/stratyx) ·
[Python package](bindings/python/README.md) ·
[JavaScript package](bindings/wasm/README.md) ·
[Architecture](ARCHITECTURE.md) ·
[System design](docs/01-architecture.md) ·
[Module map](docs/02-module-map.md) ·
[Testing](docs/03-testing.md) ·
[Roadmap](docs/04-roadmap.md) ·
[JSON Schemas](schema)

The runnable programs in this README live in
[crates/stratyx/examples](crates/stratyx/examples) and are verified by the test
suite.

## Contributing and licence

Licensed under either of the [Apache Licence, Version 2.0](LICENSE-APACHE) or
the [MIT Licence](LICENSE-MIT), at your option. Unless you explicitly state
otherwise, any contribution intentionally submitted for inclusion in this
project, as defined in the Apache-2.0 licence, shall be dual licensed as above,
without any additional terms or conditions.

Stratyx provides quantitative trading, market-microstructure simulation, and
execution analysis tools only. It is not investment advice.
