use stratyx::prelude::*;

fn main() -> Result<()> {
    let maker = StrategySpec::avellaneda_stoikov()
        .risk_aversion(0.05)
        .order_intensity(1.2)
        .volatility_ticks(2.0)
        .horizon_sec(30.0)
        .quote_lots(25)
        .max_inventory_lots(200)
        .hysteresis_ticks(1)
        .build()?;
    let strategy_json = maker.to_json()?;
    let risk = RiskPolicy::builder()
        .max_order_lots(50)
        .max_position_lots(200)
        .price_collar_whole_bps(150)
        .max_drawdown_cash(50_000.0)
        .max_otr(20.0)
        .build()?;
    let risk_json = serde_json::to_string(&risk)
        .map_err(|e| Error::invalid("risk_json", e.to_string()))?;

    let feed = datasets::l3_equity_feed()?;
    let loaded_spec = StrategySpec::from_json(&strategy_json)?;
    let loaded_risk: RiskPolicy = serde_json::from_str(&risk_json)
        .map_err(|e| Error::invalid("risk_json", e.to_string()))?;
    loaded_risk.validate()?;
    let replay = feed.replay(loaded_spec).risk_policy(loaded_risk).build()?;
    println!(
        "Persisted AS JSON: fills={} end_inv={:+} pnl=${:+.2}",
        replay.results.fill_count,
        replay.results.final_inventory_lots,
        replay.results.net_pnl_cash,
    );

    let mandate = OrderMandate::buy("AAPL", 25_000.0)
        .horizon(30.0, 6)
        .arrival_price(185.0)
        .build()?;
    let mandate_json = serde_json::to_string(&mandate)
        .map_err(|e| Error::invalid("mandate_json", e.to_string()))?;
    let methods = [
        ExecMethod::Twap,
        ExecMethod::AlmgrenChriss {
            risk_aversion_lambda: 0.0001,
            alpha_drift: 0.0,
        },
    ];
    let methods_json = serde_json::to_string(&methods)
        .map_err(|e| Error::invalid("methods_json", e.to_string()))?;
    let loaded_mandate: OrderMandate = serde_json::from_str(&mandate_json)
        .map_err(|e| Error::invalid("mandate_json", e.to_string()))?;
    let loaded_methods: Vec<ExecMethod> =
        serde_json::from_str(&methods_json)
            .map_err(|e| Error::invalid("methods_json", e.to_string()))?;
    let exec_out = feed.compare_execution(&loaded_mandate, &loaded_methods)?;
    for tr in &exec_out.trajectories {
        println!(
            "  {:<24} IS={:.2} bps risk={:.2} bps",
            tr.label, tr.expected_shortfall_bps, tr.timing_risk_std_bps,
        );
    }

    let bad_json = concat!(
        r#"{"type":"kalman_pairs","entry_z":0.5,"exit_z":1.2,"#,
        r#""stop_z":0.4,"gross_leverage":-1.0}"#,
    );
    if let Err(Error::Validation(report)) = StrategySpec::from_json(bad_json) {
        let paths: Vec<&str> =
            report.issues.iter().map(|i| i.path.as_str()).collect();
        println!(
            "Rejected invalid JSON ({} issues): {}",
            report.issues.len(),
            paths.join(", "),
        );
    }
    Ok(())
}
