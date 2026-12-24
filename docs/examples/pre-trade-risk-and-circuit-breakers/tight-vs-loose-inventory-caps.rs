use stratyx::prelude::*;

fn main() -> Result<()> {
    let feed = datasets::l3_equity_feed()?;
    let maker = StrategySpec::avellaneda_stoikov()
        .risk_aversion(0.03)
        .order_intensity(1.2)
        .volatility_ticks(2.0)
        .horizon_sec(30.0)
        .quote_lots(40)
        .max_inventory_lots(200)
        .hysteresis_ticks(1)
        .build()?;

    let policies = [
        (
            "Loose Policy",
            RiskPolicy::builder()
                .max_order_lots(100)
                .max_position_lots(250)
                .price_collar_whole_bps(150)
                .max_drawdown_cash(50_000.0)
                .max_otr(20.0)
                .build()?,
        ),
        (
            "Tight Policy",
            RiskPolicy::builder()
                .max_order_lots(15)
                .max_position_lots(30)
                .price_collar_whole_bps(100)
                .max_drawdown_cash(10_000.0)
                .max_otr(15.0)
                .build()?,
        ),
    ];

    for (label, policy) in policies {
        let run = feed.replay(maker.clone()).risk_policy(policy).build()?;
        let peak_inv = run
            .results
            .inventory_series
            .iter()
            .map(|v| v.abs() as i64)
            .max()
            .unwrap_or(0);
        println!(
            "{label:<12} orders={:3} fills={:2} maker={:5.1}% \
             peak_inv={:3} end_inv={:+4} pnl=${:+.2}",
            run.results.orders_submitted,
            run.results.fill_count,
            run.results.maker_fill_ratio * 100.0,
            peak_inv,
            run.results.final_inventory_lots,
            run.results.net_pnl_cash,
        );
        if label == "Tight Policy" {
            run.show()?;
        }
    }
    Ok(())
}
