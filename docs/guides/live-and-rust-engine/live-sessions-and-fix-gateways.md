---
description: Run unified Rust Strategy implementations inside LiveStrategySession over PaperVenueGateway and drive institutional FIX 4.4 session recovery with FixExecutionAdapter.
learn: microstructure/5.3
---

# Run a live or paper OEMS session with FIX

Stratyx enforces **`Backtest == Paper == Live` lifecycle parity**: the exact same `stratyx::strategy::Strategy` trait (`on_start`, `on_book_top`, `on_trade`, `on_bar`, `on_order_ack`, `on_fill`, `on_cancel_reject`, `on_stop`) that runs inside `Feed::replay_custom` executes unchanged inside `LiveStrategySession` over a simulated `PaperVenueGateway` or an institutional `FixExecutionAdapter`.

## Drive `LiveStrategySession`, startup reconciliation and `ReduceOnly`

Before enabling live quoting after a process restart, an OEMS must reconcile pre-existing exchange positions so neither `AccountLedger` nor `PreTradeRiskGate` starts blind. `LiveStrategySession` coordinates:

- **Startup position & open-order seeding:** `reconcile_startup_positions` and `reconcile_open_orders` synchronize `OmsManager` and `AccountLedger` prior to `session.start(...)`.
- **Live L3 book & streaming `9`-clock bar maintenance:** Inbound `BookEvent`s update per-symbol `L3SlabBook`s and optional `BarAggregator`s (`Time`, `Tick`, `Volume`, `Dollar`, `Imbalance`, `Run`) before invoking strategy callbacks.
- **Lock-free operator state transitions (`TradingState`):** `Enabled` admits all risk-compliant orders; `ReduceOnly` blocks any order that would open or increase net exposure while permitting closing orders; `Disabled` and `emergency_kill_and_stop` trip the atomic `KillSwitch` and fire `Cancel-On-Disconnect` (`COD`) across all working orders.

[paper-strategy-session.rs](../../examples/live-sessions-and-fix-gateways/paper-strategy-session.rs)

Following the session step by step:

1. **Startup reconciliation & closed-loop fill:** Seeding `5` long `AAPL` lots at `$184.80` leaves `4` lots of headroom below the strategy's `8`-lot target. On the first poll step (`t = 2,000 ns`), `TouchTakerStrategy` observes the `18,500 × 18,504` BBO and dispatches `1` `4`-lot buy at `$185.04`; the second step reconciles the `Accepted` and `Filled` reports (`2` execution reports), bringing `LiveTelemetrySnapshot` net inventory to `9` lots (`$250,001.02` mark-to-mid equity).
2. **`TradingState::ReduceOnly` & emergency kill:** Switching the session to `ReduceOnly` immediately blocks a `2`-lot buy (`add_blocked = true`) because it would expand `+9` lots to `+11` lots, while approving a position-reducing `3`-lot resting sell (`reduce_ok = true`). Invoking `emergency_kill_and_stop` cancels that `1` working sell order via `COD` and latches `kill_switch_tripped = true`.

## Manage `FIX 4.4` logon, sequence-gap recovery and execution

`FixExecutionAdapter<T: WireTransport>` implements the institutional `FIX 4.2 / 4.4` initiator state machine (`Disconnected -> LogonSent -> Active <-> RecoveryAwaitingResend -> LoggedOut`) alongside the `ExecutionGateway` trait (`NewOrderSingle 35=D`, `OrderCancelReplaceRequest 35=G`, `OrderCancelRequest 35=F`, and `ExecutionReport 35=8` drop-copy parsing).

Injecting `LoopbackWireTransport` lets you certify logon handshakes, `ResendRequest (35=2)` sequence-gap recovery, order amendments, and fill ledger settlement deterministically offline without a live broker socket:

[fix-gateway-loopback.rs](../../examples/live-sessions-and-fix-gateways/fix-gateway-loopback.rs)

Inspecting the `FIX.4.4` wire lifecycle:

- **Sequence-gap recovery:** After `send_logon` and inbound `35=A` (`34=1`) transition the session to `Active`, an out-of-order heartbeat carrying `34=4` (when `expected_inbound_seq == 2`) automatically transmits `ResendRequest (35=2, 7=2, 16=0)` and marks the gateway `RecoveryAwaitingResend` (`ConnectionHealth::Degraded`). Receiving `SequenceReset-GapFill (35=4, 123=Y, 36=5)` restores `Active` health with `next_in_seq = 5`.
- **Order entry, `35=G` amend & ledger settlement:** Submitting `ClientOrderId(701)` (`20` lots @ `$185.00`) through `LiveEngineRunner` and calling `amend_order` (`701 -> 702` @ `$185.04`) places `4` total outbound FIX frames onto the transport (`Logon`, `ResendRequest`, `NewOrderSingle 35=D`, `OrderCancelReplaceRequest 35=G`). Replaying inbound `ExecutionReport (35=8, 39=2, 31=185.04, 32=20)` reconciles `1` fill into `AccountLedger` (`$500,000.00 - 20 × $185.04 = $496,299.20` settled cash) before `send_logout(Some("EOD"))` closes the session cleanly in `LoggedOut`.

> [!NOTE]
> This chapter covers native Rust zero-allocation Tier-2 and live OEMS session components (`stratyx::live`, enabled by default on the `stratyx` crate).
