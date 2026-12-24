---
description: Quantify how FIFO versus pessimistic tail queue priority and maker-taker fee schedules reshape market-making and active strategy profitability.
learn: microstructure/2.3
---

# Compare queue models and fee schedules

Two execution assumptions dominate intraday strategy P&L: **where your passive order sits in the
resting queue**, and **whether your fills collect maker rebates or pay taker fees plus half-spread
crossing costs**. `ExecutionModel` lets unified `Runner.backtest` scripts swap both physics layers
without changing a line of strategy logic.

## Exact FIFO versus pessimistic tail queue priority

In `ExecutionModel`, `QueueModel` controls passive fill probability when market trades touch your
quoted price (`ExactL3Fifo`, `PowerLawFifo`, `ProRata`, or `PessimisticTail`). Testing every
passive quoting script under `PessimisticTail` stress-tests whether alpha survives when slower wire
placement leaves you at the back of the queue:

[queue-priority-comparison.py](../../examples/queue-depletion-and-maker-rebates/queue-priority-comparison.py)

On a \$250,000 cross-margined `AAPL` quoting run earning a `-0.25` bps maker rebate (`1.5` bps taker
fee):

- **`ExactL3Fifo`:** Executes `200` passive fills, collecting \$32.79 in net maker rebates and
  finishing at \$250,104.93.
- **`PessimisticTail`:** Cuts passive queue completions by `35%` (`130` fills instead of `200`,
  listed in the fill count drop), trimming earned rebates to \$16.52 and ending equity to
  \$250,052.87.

## Maker rebates versus taker crossing economics

For a notional fill $N = |q| \cdot p_{\text{fill}}$, net per-trade friction combines half-spread
slippage and the signed fee rate $f_{\text{bps}}$ (where $f_{\text{maker}} < 0$ credits cash back to
the account):

$$\text{Friction}_{\text{cash}} = \mathbf{1}_{\text{taker}}\,\frac{p_a - p_b}{2}\,|q| \;+\; N\,\frac{f_{\text{bps}}}{10{,}000}$$

Compare the exact same `6`/`18` EMA trend script on `NVDA` (\$250,000 initial cash, `-0.30` bps
maker rebate vs `+1.80` bps taker fee) executed via passive `Execution.PostOnlyPeg` versus
immediate `Execution.Market` sweeps:

[maker-rebate-economics.py](../../examples/queue-depletion-and-maker-rebates/maker-rebate-economics.py)

Routing rebalances through `PostOnlyPeg` incurs \$0.00 spread-crossing slippage and **earns**
\$120.70 in rebates (`Fees: -120.70`), finishing at \$292,372.40. Executing the same signal via
`Market` sweeps pays `+723.20` in explicit taker fees plus \$281.25 in half-spread slippage,
reducing terminal equity from \$292,372.40 down to \$291,196.79.

> [!NOTE]
> `Stratyx` follows the institutional ledger convention where negative `total_fees_cash` represents
> net maker rebates credited to cash, while positive `total_fees_cash` represents net exchange fees
> paid.
