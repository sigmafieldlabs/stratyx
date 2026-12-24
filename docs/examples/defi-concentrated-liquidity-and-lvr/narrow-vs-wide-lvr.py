import stratyx as sx

swaps = [90.0, -290000.0, 120.0, 110.0, -360000.0, 85.0]
ranges = [
    ("Narrow [3460, 3540]", 3460.0, 3540.0, 320000.0),
    ("Medium [3250, 3750]", 3250.0, 3750.0, 200000.0),
    ("Wide   [2900, 4100]", 2900.0, 4100.0, 130000.0),
]

for label, lo, hi, liq in ranges:
    s = sx.simulate_concentrated_amm(
        initial_spot=3500.0,
        fee_whole_bps=5,
        price_lower=lo,
        price_upper=hi,
        liquidity=liq,
        hedge_band_token0=0.5,
        signed_swaps=swaps,
    )
    print(
        f"{label} -> Fees: ${s['lp_fees_earned_quote']:.2f}"
        f" | LVR: ${s['cumulative_lvr_quote']:.2f}"
        f" | Net: {s['net_fee_minus_lvr_quote']:+.2f}"
        f" | Hedges: {s['hedge_trade_count']}"
        f" | Ticks: {s['ticks_crossed']}"
    )
