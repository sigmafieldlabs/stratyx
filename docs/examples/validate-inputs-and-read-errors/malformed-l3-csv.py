import stratyx as sx

bad_csv = """ts_ns,action,symbol,order_id,side,price,qty
not_a_timestamp,add,AAPL,101,Buy,185.00,100
1792071000005000000,add,AAPL,102,Hold,185.04,100
1792071000010000000,add,AAPL,103,Buy,-185.01,100
"""

try:
    sx.Feed.from_l3_csv(bad_csv, 100.0)
except sx.ValidationError as err:
    print(f"Collected {len(err.issues)} CSV issues:")
    for issue in err.issues:
        print(f"  {issue['path']} -> {issue['message']}")
