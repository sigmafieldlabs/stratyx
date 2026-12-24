use stratyx::prelude::*;

fn main() -> Result<()> {
    let bars_csv = "\
symbol,open_ns,close_ns,open,high,low,close,volume
AAPL,1682812800000000000,1682899200000000000,168.00,170.00,167.50,169.00,500000
MSFT,1682812800000000000,1682899200000000000,305.00,309.00,304.00,308.00,400000
AAPL,1683417600000000000,1683504000000000000,169.00,170.00,167.80,168.50,510000
MSFT,1683417600000000000,1683504000000000000,308.00,313.00,307.50,312.50,420000
AAPL,1684022400000000000,1684108800000000000,168.50,171.00,168.00,170.20,530000
MSFT,1684022400000000000,1684108800000000000,312.50,314.00,310.00,311.00,410000
AAPL,1684627200000000000,1684713600000000000,170.20,176.50,170.00,176.00,590000
MSFT,1684627200000000000,1684713600000000000,311.00,312.00,307.00,308.00,430000
AAPL,1685232000000000000,1685318400000000000,176.00,180.50,175.80,180.00,610000
MSFT,1685232000000000000,1685318400000000000,308.00,309.50,305.50,306.50,405000
";
    let fund_csv = "\
symbol,period_end_ns,known_at_ns,metric,value
AAPL,1672444800000000000,1676419200000000000,eps,1.88
MSFT,1672444800000000000,1676419200000000000,eps,2.32
AAPL,1680220800000000000,1684108800000000000,eps,2.65
MSFT,1680220800000000000,1684108800000000000,eps,2.45
";

    let univ = Universe::builder()
        .bars_csv(bars_csv, 100.0)
        .fundamentals_csv(fund_csv)
        .build()?;
    let aapl = SymbolId::new("AAPL")?;
    let msft = SymbolId::new("MSFT")?;

    let run = univ
        .backtest_custom("PIT Filing Rotation", |ctx| {
            let a = ctx.fundamental(aapl, "eps").unwrap_or(0.0);
            let m = ctx.fundamental(msft, "eps").unwrap_or(0.0);
            let w = if a > m {
                vec![0.5, -0.5]
            } else {
                vec![-0.5, 0.5]
            };
            println!(
                "Step {}: AAPL eps={a:.2}, MSFT eps={m:.2} -> [{:.1}, {:.1}]",
                ctx.period_index(),
                w[0],
                w[1]
            );
            w
        })?
        .build()?;
    println!("Final equity: ${:.2}", run.results.final_equity);
    Ok(())
}
