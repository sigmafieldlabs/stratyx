use stratyx::evaluate_tca_json;
use stratyx::prelude::*;

fn main() -> Result<()> {
    let universe = datasets::multi_asset_universe()?;
    let bt = universe
        .backtest(
            StrategySpec::kalman_pairs()
                .thresholds(1.75, 0.35, 4.0)
                .gross_leverage(1.0)
                .build()?,
        )
        .benchmark("SPY")
        .build()?;

    let raw_json = serde_json::to_string(&bt.results)
        .map_err(|e| Error::invalid("results_json", e.to_string()))?;
    let audit: serde_json::Value = serde_json::from_str(&raw_json)
        .map_err(|e| Error::invalid("audit_parse", e.to_string()))?;
    let pts = audit["equity_curve"].as_array().map_or(0, Vec::len);
    println!(
        "Audit Backtest JSON: strategy='{}' points={pts} final=${:.2}",
        audit["strategy_name"].as_str().unwrap_or(""),
        audit["final_equity"].as_f64().unwrap_or(0.0),
    );
    println!(
        "  Sharpe={:.2} PSR={:.1}% CF_VaR99={:.2}%",
        audit["annualized_sharpe"].as_f64().unwrap_or(0.0),
        audit["probabilistic_sharpe_prob"].as_f64().unwrap_or(0.0) * 100.0,
        audit["risk_metrics"]["cornish_fisher_var_99"]
            .as_f64()
            .unwrap_or(0.0)
            * 100.0,
    );

    let tca_req = serde_json::json!({
        "side": "Buy",
        "target_qty": 10000.0,
        "executed_qty": 9500.0,
        "decision_price": 185.00,
        "arrival_price": 185.04,
        "avg_fill_price": 185.12,
        "horizon_close_price": 185.30,
        "explicit_fees_cash": 19.00
    });
    let tca_raw = evaluate_tca_json(&tca_req.to_string())?;
    let tca_res: serde_json::Value = serde_json::from_str(&tca_raw)
        .map_err(|e| Error::invalid("tca_parse", e.to_string()))?;
    println!(
        "Audit TCA JSON: delay=${:.2} impact=${:.2} \
         opp=${:.2} total={:.2} bps",
        tca_res["delay_cost_cash"].as_f64().unwrap_or(0.0),
        tca_res["execution_impact_cash"].as_f64().unwrap_or(0.0),
        tca_res["opportunity_cost_cash"].as_f64().unwrap_or(0.0),
        tca_res["total_shortfall_bps"].as_f64().unwrap_or(0.0),
    );
    Ok(())
}
