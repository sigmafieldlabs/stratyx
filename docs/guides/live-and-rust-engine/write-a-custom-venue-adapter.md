---
description: Implement custom MarketDataFeed and ExecutionGateway ports over WireTransport and audit every stage of the SEC Rule 15c3-5 pre-trade risk firewall.
learn: microstructure/5.3
---

# Write a custom exchange or broker adapter

Stratyx never hardcodes proprietary exchange SDKs inside its simulation or OEMS core. Instead, `stratyx::live` defines three clean, synchronous port traits so you can connect any WebSocket crypto venue, REST/FIX prime broker, or kernel-bypass multicast feed (`BYOK` — Bring Your Own Keys) while inheriting Stratyx's order management, lot accounting, binary journaling, and `5`-stage pre-trade risk firewall:

| Trait | Responsibility |
| --- | --- |
| `WireTransport` | Frame-oriented text/binary I/O (`TokioWsTransport`, TCP/TLS socket, or deterministic `LoopbackWireTransport`) |
| `MarketDataFeed` | Reports `ConnectionHealth`, sends subscription frames (`subscribe_book`), and decodes inbound wire frames into `BookEvent`s |
| `ExecutionGateway` | Advertises `VenueCapabilities`, dispatches `submit_order` / `cancel_order`, polls `LiveExecutionReport`s, and executes `cancel_all_on_disconnect` (`COD`) |

## Implement `MarketDataFeed` and `ExecutionGateway`

Build your adapter generic over `T: WireTransport`. During unit testing and CI certification, inject `LoopbackWireTransport::connected()` to feed recorded wire frames and inspect every outbound byte; in production, swap in `TokioWsTransport` or your colocation socket wrapper without changing a line of protocol or risk logic.

[custom-gateway-driver.rs](../../examples/write-a-custom-venue-adapter/custom-gateway-driver.rs)

Driving `CustomWireFeed` and `CustomWireGateway` inside `LiveEngineRunner`:

1. `submit_risk_checked_order` approves orders `#1` (`10` lots @ `18,500`) and `#2` (`10` lots @ `18,495`), emitting `NEW|1|AAPL|Buy|18500|10` and `NEW|2|AAPL|Buy|18495|10` onto the wire.
2. `runner.step_once(...)` drains `1` normalized `BookEvent::AddOrder` from `CustomWireFeed` and `1` `LiveExecutionReport::Filled` (`10` lots on order `#1`) from `CustomWireGateway`, updating `AccountLedger` net position to `10` lots and removing `#1` from working orders.
3. Calling `runner.trigger_kill_switch_and_cod()` trips the atomic `KillSwitch`, transitions `TradingState` to `Disabled`, and invokes `cancel_all_on_disconnect()`, transmitting `CANCEL|2` for the sole remaining working order (`cod_cancels = 1`).

## Certify the 5-stage `SEC Rule 15c3-5` pre-trade risk firewall

Every order submitted through `LiveEngineRunner::submit_risk_checked_order` or `LiveStrategySession` traverses five synchronous firewalls before `ExecutionGateway::submit_order` is ever called:

1. **Gateway health & `TradingStateSwitch`:** Blocks orders when `ConnectionHealth::Disconnected`, `TradingState::Disabled`, or when `TradingState::ReduceOnly` is active and the order does not strictly reduce `|net_qty|`.
2. **`PreTradeRiskGate` (`SEC Rule 15c3-5` bitmask):** Evaluates all threshold checks simultaneously in a single branch-minimal pass, accumulating violated bit flags into `RiskRejectMask(u32)`:
   - `0x01` (`KILL_SWITCH_TRIPPED`),
   - `0x02` (`MAX_ORDER_QTY`),
   - `0x04` (`MAX_WORST_CASE_POSITION`),
   - `0x08` (`FAT_FINGER_PRICE_COLLAR`),
   - `0x10` (`DRAWDOWN_BREACH`).
3. **`DuplicateLoopGuard`:** Sliding nanosecond fingerprint window detecting runaway callback loops emitting more than $N$ identical `(symbol, side, price, qty)` orders inside `loop_window_ns`—automatically tripping the hardware-atomic `KillSwitch`!
4. **`OtrThrottle` (`MiFID II RTS 9`):** Enforces $(\text{orders}) / (\text{fills} + 1) \le \text{OTR}_{\max}$ once `otr_grace_orders` have been consumed.
5. **`OrderRateLimiter`:** Token-bucket burst and sustained messages-per-second throttle protecting against exchange IP/session bans.

[pre-trade-firewall-audit.rs](../../examples/write-a-custom-venue-adapter/pre-trade-firewall-audit.rs)

Notice how the bitmask and circuit breakers behave under stress:

- Order `#1` (`45` lots @ `18,500`) clears all five stages (`pass = true`) and rests `45` open buy lots in `OmsManager`.
- Order `#2` (`60` lots @ `19,000` against `18,500` reference mid) violates clip size (`60 > 50` $\to$ `0x02`), projected worst-case position (`45 + 60 = 105 > 80` $\to$ `0x04`), and the `+100`-bps fat-finger collar (`+270.3` bps $\to$ `0x08`) simultaneously—returning combined bitmask `0xe` (`0x02 | 0x04 | 0x08`) in one atomic rejection and writing a `STRX` risk-rejection journal frame.
- Order `#3` (`40` lots @ `18,500`) passes the `50`-lot single-clip check on its own, but `PositionTracker::projected_abs_exposure` catches that `45` working open lots plus `40` new lots (`85 > 80`) breaches `max_position_qty` (`pos_breach = true`).
- Orders `#4`, `#5`, and `#6` send identical `(AAPL, Buy, 18490, 10)` fingerprints within `200` nanoseconds (`< 5,000,000 ns` window with `max_identical_orders_in_window = 2`); the third duplicate trips `DuplicateLoopGuard` (`loop_tripped = true`), automatically latching `kill_switch = true` and recording `9` causal `AuditTick`s alongside `72` bytes of checksummed `STRX` audit journal.

> [!NOTE]
> This chapter covers native Rust zero-allocation Tier-2 and live OEMS gateway traits (`stratyx::live` and `stratyx::oms`).
