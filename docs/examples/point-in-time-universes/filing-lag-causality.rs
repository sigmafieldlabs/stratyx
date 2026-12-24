use stratyx::prelude::*;

fn main() -> Result<()> {
    let bars_csv = "\
symbol,open_ns,close_ns,open,high,low,close,volume
AAPL,1682812800000000000,1682899200000000000,168.00,170.00,167.50,169.50,500000
AAPL,1683417600000000000,1683504000000000000,169.50,172.50,169.00,172.00,520000
AAPL,1684022400000000000,1684108800000000000,172.00,173.50,171.50,173.00,540000
AAPL,1684627200000000000,1684713600000000000,173.00,176.00,172.50,175.20,560000
";
    let fund_csv = "\
symbol,period_end_ns,known_at_ns,metric,value
AAPL,1672444800000000000,1676419200000000000,eps,1.88
AAPL,1680220800000000000,1684108800000000000,eps,2.65
AAPL,1680220800000000000,1684108800000000000,fcf_yield,0.042
";

    let univ = Universe::builder()
        .bars_csv(bars_csv, 100.0)
        .fundamentals_csv(fund_csv)
        .build()?;
    let aapl = SymbolId::new("AAPL")?;
    let pre_ns = UnixNanos(1_683_504_000_000_000_000);
    let post_ns = UnixNanos(1_684_108_800_000_000_000);

    let pre_eps = univ.fundamental_as_of(aapl, "eps", pre_ns).unwrap_or(0.0);
    let post_eps = univ.fundamental_as_of(aapl, "eps", post_ns).unwrap_or(0.0);
    let pre_fcf = univ
        .fundamental_as_of(aapl, "fcf_yield", pre_ns)
        .map_or_else(|| String::from("none"), |v| format!("{v:.3}"));
    let post_fcf = univ
        .fundamental_as_of(aapl, "fcf_yield", post_ns)
        .unwrap_or(0.0);

    println!("Before 10-Q filing: eps={pre_eps:.2} | fcf_yield={pre_fcf}");
    println!("On 10-Q filing day: eps={post_eps:.2} | fcf_yield={post_fcf:.3}");
    Ok(())
}
