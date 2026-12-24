---
description: Simulate Uniswap v3 concentrated-liquidity positions, track pathwise Loss-Versus-Rebalancing (LVR) against swap fee revenue, and compare CEX delta-hedged tick ranges.
learn: microstructure/3.4
---

# Model Uniswap v3 liquidity and LVR

Providing concentrated liquidity on an Automated Market Maker (`AMM`) such as `Uniswap v3` over a
finite price interval $[P_a, P_b]$ amplifies swap fee yield per dollar of capital, but simultaneously
amplifies **short-gamma convexity**: arbitrageurs trade against stale pool prices whenever external
centralized-exchange (`CEX`) spot moves, generating **Loss-Versus-Rebalancing (`LVR`)**.

## Concentrated reserves, option-equivalent delta, and LVR

Inside an active range $S \in [P_a, P_b]$ with invariant liquidity $L$, real base (`token0`) and
quote (`token1`) holdings satisfy the shifted constant-product curve, giving an option-equivalent
base-token delta $\Delta_{\text{LP}}(S)$ and negative gamma $\Gamma_{\text{LP}}(S)$:

$$\left(x + \frac{L}{\sqrt{P_b}}\right)\left(y + L\sqrt{P_a}\right) = L^2, \qquad \Delta_{\text{LP}}(S) = L\left(\frac{1}{\sqrt{S}} - \frac{1}{\sqrt{P_b}}\right), \qquad \Gamma_{\text{LP}}(S) = -\frac{L}{2\,S^{3/2}}$$

Under diffusive spot volatility $\sigma$, Milionis, Moallemi, Roughgarden, and Zhang show that
instantaneous arbitrage leakage (`LVR`) accrues at rate $\frac{1}{2}\sigma^2 S^2 |\Gamma_{\text{LP}}(S)|$.
Simulate an `ETH/USDC` `5`-bps pool (`initial_spot = 3500.0`, range `[\$3,250, \$3,750]`,
`liquidity = 250,000`) paired with a CEX perpetual delta-hedger (`hedge_band_token0 = 0.5` ETH) over
an 8-swap order-flow sequence (`> 0` sells `ETH`, `< 0` sells `USDC`):

[concentrated-range-swaps.py](../../examples/defi-concentrated-liquidity-and-lvr/concentrated-range-swaps.py)

As spot oscillates from \$3,500.00 to \$3,484.18 (`0` discrete tick-spacing boundaries crossed), the
LP earns \$192.36 in `5`-bps swap fees against \$1,286.90 of realized pathwise `LVR` (`-1094.54` net
fee minus LVR), ending with `152.870` ETH of pool delta offset across `8` CEX perpetual rebalance
hedges.

## Compare narrow versus wide LP concentration

Concentrating capital into a narrower bracket $[P_a, P_b]$ raises active liquidity $L$—increasing fee
capture while spot stays centered, but accelerating gamma exposure and exiting the active fee-earning
range sooner during directional breakouts:

[narrow-vs-wide-lvr.py](../../examples/defi-concentrated-liquidity-and-lvr/narrow-vs-wide-lvr.py)

Across a large directional volatility shock:

- **`Narrow [3460, 3540]` (`L = 320,000`):** Crosses `3` discrete tick boundaries and exits its
  active range early—halting both fee accrual (\$263.15) and CEX delta rebalancing after `3` hedges
  (\$19,871.88 cumulative LVR, `-19608.73` net).
- **`Medium [3250, 3750]` (`L = 200,000`):** Traverses `3` tick boundaries and remains active longer,
  collecting \$617.24 in fees across `6` CEX delta hedges (\$44,428.62 LVR, `-43811.38` net).
- **`Wide [2900, 4100]` (`L = 130,000`):** Remains continuously in-range (`0` boundary crossings),
  collecting the highest cumulative fees (\$765.86) while remaining exposed to full-path convexity
  across `6` hedges (\$56,176.47 LVR, `-55410.61` net).

> [!WARNING]
> Unhedged LP backtests that report fee APR without subtracting pathwise `LVR` confuse short-option
> premium with risk-free yield. Always evaluate `net_fee_minus_lvr_quote` net of CEX perp hedging
> friction.
