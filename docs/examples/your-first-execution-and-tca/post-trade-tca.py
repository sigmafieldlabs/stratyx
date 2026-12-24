import stratyx as sx

tca = sx.datasets.sample_fills_tca()
sf = tca.shortfall
print(
    f"Delay: ${sf['delay_cost_cash']:.2f}"
    f" | Impact: ${sf['execution_impact_cash']:.2f}"
    f" | Fees: ${sf['explicit_fees_cash']:.2f}"
    f" | Opp: ${sf['opportunity_cost_cash']:.2f}"
)
for v in tca.venue_scorecards:
    print(
        f"{v['venue']}: {v['fill_count']} fills"
        f" | Rebate {v['net_rebate_bps']:.2f} bps"
        f" | Net +1s {v['net_markout_1s_bps']:.2f} bps"
    )
print(tca, end="")
tca.show()
