import stratyx as sx

feed = sx.datasets.l3_equity_feed()
bad_mandate = sx.OrderMandate.buy(
    "AAPL",
    -500.0,
    slices=1,
    arrival_price=0.0,
    temp_impact_eta=-0.01,
)

try:
    feed.compare_execution(bad_mandate, [sx.ExecMethod.twap()])
except sx.ValidationError as err:
    print(f"Mandate rejected with {len(err.issues)} issues:")
    for issue in err.issues:
        print(f"  {issue['path']} -> {issue['message']}")
