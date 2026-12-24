import stratyx as sx

tca = sx.datasets.sample_fills_tca()
print(
    f"Shortfall: {tca.total_shortfall_bps:.2f} bps"
    f" (${tca.total_shortfall_cash:.2f})"
    f" across {len(tca.venue_scorecards)} venues"
)
print(tca, end="")
tca.show()
