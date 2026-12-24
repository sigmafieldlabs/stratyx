use stratyx::prelude::*;

fn main() -> Result<()> {
    let bad_mandate = OrderMandate::buy("AAPL", -500.0)
        .horizon(30.0, 1)
        .arrival_price(0.0)
        .impact(-0.01, 0.000005)
        .build();

    match bad_mandate {
        Err(Error::Validation(report)) => {
            println!("Mandate rejected with {} issues:", report.issues.len());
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
