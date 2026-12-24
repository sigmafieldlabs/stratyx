import stratyx as sx

for strike in (175.0, 185.0, 195.0):
    put_px = sx.american_option_baw(
        is_call=False,
        spot=185.0,
        strike=strike,
        time_to_expiry_years=0.5,
        vol=0.24,
        rate=0.05,
        dividend_yield=0.0,
    )
    call_no_div = sx.american_option_baw(
        is_call=True,
        spot=185.0,
        strike=strike,
        time_to_expiry_years=0.5,
        vol=0.24,
        rate=0.05,
        dividend_yield=0.0,
    )
    call_div = sx.american_option_baw(
        is_call=True,
        spot=185.0,
        strike=strike,
        time_to_expiry_years=0.5,
        vol=0.24,
        rate=0.05,
        dividend_yield=0.04,
    )
    print(
        f"K=${strike:.0f} -> Put: ${put_px:.4f}"
        f" | Call (q=0%): ${call_no_div:.4f}"
        f" | Call (q=4%): ${call_div:.4f}"
    )
