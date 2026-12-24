# Order books and queue physics

## Level-3 Market-By-Order (`L3SlabBook`)

`L3SlabBook` maintains exact order-level priority across two sorted `PriceLadder` sides (`Buy`
descending from best bid $P_t^{\text{bid}}$, `Sell` ascending from best ask $P_t^{\text{ask}}$).
Each price level holds a doubly linked `FIFO` queue of `OrderNode` indices inside a pre-allocated
slab:

- **`AddOrder`:** Appends a new resting order to the tail of its price level queue (or matches
  immediately when marketable in `MatchingEngine`).
- **`CancelOrder` / size reduction:** Removes the node or decrements remaining quantity **without**
  losing queue priority.
- **`ModifyOrder` (price change or size increase):** Cancels existing priority and re-inserts at the
  tail of the target price level.
- **`ExecuteOrder`:** Depletes resting volume from the head of the queue (`FIFO`) or proportionally
  across resting orders (`MatchingAlgorithm::ProRata`, used in short-term interest-rate futures and
  listed options).

### Top-of-book imbalance and Stoikov microprice

Given best bid $(P_t^{\text{bid}}, Q_t^{\text{bid}})$ and best ask
$(P_t^{\text{ask}}, Q_t^{\text{ask}})$ with $Q_t^{\text{bid}} + Q_t^{\text{ask}} > 0$:

$$
S_t = \frac{P_t^{\text{bid}} + P_t^{\text{ask}}}{2}, \qquad
I_t = \frac{Q_t^{\text{bid}} - Q_t^{\text{ask}}}{Q_t^{\text{bid}} + Q_t^{\text{ask}}} \in [-1, +1]
$$

$$
P_t^{\text{micro}} = \frac{P_t^{\text{bid}}\,Q_t^{\text{ask}} + P_t^{\text{ask}}\,Q_t^{\text{bid}}}{Q_t^{\text{bid}} + Q_t^{\text{ask}}}
= S_t + \frac{s_t}{2}\,I_t
$$

where $s_t = P_t^{\text{ask}} - P_t^{\text{bid}}$ is the quoted spread. When $Q_t^{\text{bid}} \gg Q_t^{\text{ask}}$,
buying pressure tilts $P_t^{\text{micro}}$ toward the ask.

---

## Execution instructions & self-trade prevention

- **`PostOnly` (Add-Liquidity-Only):** Rejects any limit order whose price would cross the opposite
  touch ($P_{\text{limit}}^{\text{buy}} \ge P_t^{\text{ask}}$ or
  $P_{\text{limit}}^{\text{sell}} \le P_t^{\text{bid}}$), guaranteeing maker execution.
- **`PostOnlySlide`:** Automatically slides a would-cross passive order to one tick inside the
  opposite touch ($P_t^{\text{ask}} - 1$ for buys, $P_t^{\text{bid}} + 1$ for sells).
- **`Iceberg` (`display_qty`):** Exposes `display_qty` at the front of the level and replenishes
  from hidden reserve at the **tail** of the queue only after the displayed slice is exhausted.
- **Self-Trade Prevention (`STP`):** Supports `CancelNewest`, `CancelOldest`, `CancelBoth`, and
  `DecrementAndCancel` when an incoming order encounters a resting order sharing the same account or
  strategy tag.

---

## Wire latency & passive queue depletion (`L3ReplaySimulator`)

Closed-loop L3 simulation models three distinct one-way delays via `LatencyProfile`:

1. **Market-data feed delay ($\Delta_{\text{md}}$):** Strategy observes exchange event $e_k$ at
   $t_k + \Delta_{\text{md}}$.
2. **Order-entry wire delay ($\Delta_{\text{entry}}$):** Submitted orders and cancellations arrive at
   the matching engine at $t_{\text{submit}} + \Delta_{\text{entry}}$. If an aggressive sweep hits a
   resting quote at the exchange before its in-flight cancel arrives, the simulator fills the
   resting quote and delivers an authentic `CancelReject` race notification.
3. **Execution-report delay ($\Delta_{\text{ack}}$):** `OrderAck`, `Fill`, and `CancelReject`
   messages reach the strategy at $t_{\text{venue}} + \Delta_{\text{ack}}$.

When replaying historical tape where individual resting order IDs behind our simulated order are
unobserved (or when stress-testing queue assumptions), `QueueDepletionModel` controls how
non-execution cancellations at our price level reduce `qty_ahead`:

- **`ExactL3Fifo`:** Exact Market-By-Order position tracking ($100\%$ fidelity on L3 MBO feeds).
- **`PowerLaw { alpha }`:** Position-weighted cancellation probability favoring tail cancellations
  over front-of-queue cancellations (Cont & de Larrard).
- **`ProRata`:** Fill allocation proportional to $q_{\text{order}} / Q_{\text{level}}$.
- **`PessimisticTail`:** Attributes $100\%$ of level cancellations behind our order until `qty_ahead`
  is cleared solely by aggressive trades (conservative lower bound on passive fill rate).
