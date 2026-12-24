import stratyx as sx

swaps = [18.0, -55000.0, 22.0, -68000.0, -45000.0, 16.0, -52000.0, 19.0]
sim = sx.simulate_concentrated_amm(
    initial_spot=3500.0,
    fee_whole_bps=5,
    price_lower=3250.0,
    price_upper=3750.0,
    liquidity=250000.0,
    hedge_band_token0=0.5,
    signed_swaps=swaps,
)

print(
    f"Spot: ${sim['initial_spot']:.2f} -> ${sim['final_spot']:.2f}"
    f" | Ticks crossed: {sim['ticks_crossed']}"
)
print(
    f"LP fees: ${sim['lp_fees_earned_quote']:.2f}"
    f" | LVR: ${sim['cumulative_lvr_quote']:.2f}"
    f" | Net: {sim['net_fee_minus_lvr_quote']:+.2f}"
)
print(
    f"Final LP delta: {sim['final_lp_delta']:.3f} ETH"
    f" | CEX hedges: {sim['hedge_trade_count']}"
)
