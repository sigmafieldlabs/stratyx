import stratyx as sx

feed = sx.datasets.l3_equity_feed()
mandate = sx.datasets.execution_mandate()
methods = [
    sx.ExecMethod.twap(),
    sx.ExecMethod.vwap(1.2),
    sx.ExecMethod.almgren_chriss(0.0001, 0.0),
    sx.ExecMethod.obizhaeva_wang(0.15),
]
frontier = feed.compare_execution(mandate, methods)

for row in frontier.trajectories:
    print(
        f"{row['label']}: IS {row['expected_shortfall_bps']:.2f} bps"
        f" | Std {row['timing_risk_std_bps']:.2f} bps"
    )
print(frontier, end="")
frontier.show()
