use stratyx::execution::MultiAssetAcSpec;
use stratyx::prelude::*;

fn main() -> Result<()> {
    let syms = ["AAPL", "MSFT", "NVDA"];
    let h_mat = vec![
        0.030, 0.008, 0.010, 0.008, 0.026, 0.009, 0.010, 0.009, 0.042,
    ];
    let cov_mat = vec![
        0.022, 0.015, 0.019, 0.015, 0.018, 0.016, 0.019, 0.016, 0.036,
    ];

    let unhedged = OrderMandate::solve_basket(
        &syms,
        &MultiAssetAcSpec {
            initial_quantities: vec![12_000.0, 0.0, 0.0],
            horizon_sec: 900.0,
            steps: 6,
            risk_aversion: 1e-4,
            temp_impact_matrix: h_mat.clone(),
            covariance_matrix: cov_mat.clone(),
            perm_impact_matrix: None,
        },
    )?;
    let hedged = OrderMandate::solve_basket(
        &syms,
        &MultiAssetAcSpec {
            initial_quantities: vec![12_000.0, -7_500.0, -4_500.0],
            horizon_sec: 900.0,
            steps: 6,
            risk_aversion: 1e-4,
            temp_impact_matrix: h_mat,
            covariance_matrix: cov_mat,
            perm_impact_matrix: None,
        },
    )?;
    println!(
        "unhedged_std=${:.2} | hedged_std=${:.2}",
        unhedged.schedule.execution_variance.sqrt(),
        hedged.schedule.execution_variance.sqrt()
    );
    println!("{hedged}");
    hedged.show()?;
    Ok(())
}
