use stratyx::execution::MultiAssetAcSpec;
use stratyx::prelude::*;

fn main() -> Result<()> {
    let h_mat = vec![
        0.030, 0.008, 0.010, 0.008, 0.026, 0.009, 0.010, 0.009, 0.042,
    ];
    let cov_mat = vec![
        0.022, 0.015, 0.019, 0.015, 0.018, 0.016, 0.019, 0.016, 0.036,
    ];

    let run = OrderMandate::solve_basket(
        &["AAPL", "MSFT", "NVDA"],
        &MultiAssetAcSpec {
            initial_quantities: vec![12_000.0, 8_000.0, 15_000.0],
            horizon_sec: 900.0,
            steps: 6,
            risk_aversion: 1e-4,
            temp_impact_matrix: h_mat,
            covariance_matrix: cov_mat,
            perm_impact_matrix: None,
        },
    )?;
    println!("{run}");
    run.show()?;

    let risk_std = run.schedule.execution_variance.sqrt();
    println!(
        "impact=${:.2} | risk_std=${risk_std:.2}",
        run.schedule.expected_impact_cost
    );
    Ok(())
}
