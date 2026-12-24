import stratyx as sx

bars_csv = """symbol,open_ns,close_ns,open,high,low,close,volume
AAPL,1682812800000000000,1682899200000000000,168.00,170.00,167.50,169.50,500000
AAPL,1683417600000000000,1683504000000000000,169.50,172.50,169.00,172.00,520000
AAPL,1684022400000000000,1684108800000000000,172.00,173.50,171.50,173.00,540000
AAPL,1684627200000000000,1684713600000000000,173.00,176.00,172.50,175.20,560000
"""

fund_csv = """symbol,period_end_ns,known_at_ns,metric,value
AAPL,1672444800000000000,1676419200000000000,eps,1.88
AAPL,1680220800000000000,1684108800000000000,eps,2.65
AAPL,1680220800000000000,1684108800000000000,fcf_yield,0.042
"""

univ = sx.Universe.from_bars_csv(bars_csv, 100.0, fundamentals_csv=fund_csv)
pre_ns = 1683504000000000000
post_ns = 1684108800000000000

pre_eps = univ.fundamental_as_of("AAPL", "eps", pre_ns)
post_eps = univ.fundamental_as_of("AAPL", "eps", post_ns)
pre_fcf = univ.fundamental_as_of("AAPL", "fcf_yield", pre_ns)
post_fcf = univ.fundamental_as_of("AAPL", "fcf_yield", post_ns)

print(f"Before 10-Q filing: eps={pre_eps:.2f} | fcf_yield={pre_fcf or 'none'}")
print(f"On 10-Q filing day: eps={post_eps:.2f} | fcf_yield={post_fcf:.3f}")
