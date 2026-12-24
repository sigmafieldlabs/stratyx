---
description: Fit arbitrage-checked Gatheral SVI implied-volatility smiles to option-chain quotes and price American early-exercise options via Barone-Adesi & Whaley.
learn: microstructure/3.3
numbers: [0.01]
---

# Calibrate SVI smiles and price American options

Quoting a multi-strike options chain requires two building blocks: a **smooth, arbitrage-free
implied-volatility smile** across strikes so thinly traded wings cannot be picked off by butterfly or
calendar arbitrage, and a **fast analytical early-exercise pricer** for American-style single-stock
and ETF options.

## Fit an arbitrage-checked Gatheral SVI smile

Gatheral's raw Stochastic Volatility Inspired (`SVI`) parameterization models total implied variance
$w(k) = \sigma_{\text{imp}}^2(k)\,T$ as a hyperbola in log-moneyness $k = \ln(K / F)$:

$$w(k) = a + b\left(\rho\,(k - m) + \sqrt{(k - m)^2 + \sigma^2}\right)$$

`SviSmileSurface` enforces strict variance positivity and Roger Lee's asymptotic wing-slope bound
throughout coordinate calibration:

$$a + b\,\sigma\sqrt{1 - \rho^2} > 0, \qquad b\,(1 + |\rho|) \le 4, \qquad |\rho| < 1$$

Calibrate an SVI smile at $T = 1.0$ year around a \$185.00 forward (`18,500` penny ticks) across five
equity-skewed strikes from \$170.00 (`29.50%` IV) to \$200.00 (`22.80%` IV):

[svi-smile-calibration.py](../../examples/options-smiles-and-american-quoting/svi-smile-calibration.py)

The calibrated surface reproduces the put-skewed smile—from `29.38%` at \$170.00 through `23.38%`
at-the-money (\$185.00) to `22.75%` on the \$200.00 call wing—within `-11.6` to `+13.8` volatility
basis points across all five strikes while guaranteeing valid wing asymptotes.

> [!NOTE]
> `calibrate_svi_smile` (`calibrateSviSmile` in JavaScript, `SviSmileSurface::calibrate_from_chain`
> in Rust) accepts forward and strike levels in integer tick units (`18500.0` for \$185.00 at
> \$0.01 ticks) so the resulting surface plugs directly into tick-denominated `OptionsChainQuoter`
> order books.

## Price American puts and dividend-paying calls

Listed single-name equity options settle American-style. Using the Barone-Adesi & Whaley (`BAW`)
quadratic early-exercise approximation (`american_option_baw` / `americanOptionBaw` /
`american_baw_price`), value of an American option decomposes into its discounted Black-76 European
value plus a non-negative early-exercise premium beyond critical boundary $S^*$:

$$V_{\text{Amer}}(S) = V_{\text{Euro}}(S) + A_2 \left(\frac{S}{S^*}\right)^{q_{\text{root}}}$$

Compare `0.5`-year American puts and calls across strikes \$175, \$185, and \$195 (`spot = 185.0`,
`vol = 0.24`, `rate = 0.05`) under zero dividends (`q = 0%`) versus a `4%` continuous dividend yield
(`q = 0.04`):

[american-early-exercise.py](../../examples/options-smiles-and-american-quoting/american-early-exercise.py)

For a non-dividend-paying underlying (`q = 0%`), optimal early exercise never triggers on calls
(\$20.5125 at $K = \$175$, \$14.7729 at $K = \$185$, \$10.2601 at $K = \$195$), whereas American puts
carry positive interest-rate early-exercise value (\$15.4455 in-the-money at $K = \$195$). Introducing
a `4%` dividend yield lowers forward drift $(r - q)$ and activates call early-exercise optionality,
repricing the three calls to \$17.9787, \$12.6892, and \$8.6276.
