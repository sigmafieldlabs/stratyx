use stratyx::prelude::*;

fn main() -> Result<()> {
    let bad_csv = "\
ts_ns,action,symbol,order_id,side,price,qty
not_a_timestamp,add,AAPL,101,Buy,185.00,100
1792071000005000000,add,AAPL,102,Hold,185.04,100
1792071000010000000,add,AAPL,103,Buy,-185.01,100
";

    match Feed::from_l3_csv(bad_csv, 100.0) {
        Err(Error::Validation(report)) => {
            println!("Collected {} CSV issues:", report.issues.len());
            for issue in &report.issues {
                println!("  {} -> {}", issue.path, issue.message);
            }
        }
        other => {
            other?;
        }
    }
    Ok(())
}
