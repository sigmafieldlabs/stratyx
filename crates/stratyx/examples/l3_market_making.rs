//! Queue-position-aware L3 market-making replay (`Avellaneda-Stoikov` & `GLFT`) with volume-run
//! bar resampling and SEC Rule 15c3-5 pre-trade risk enforcement.

use std::io::Write as _;

use stratyx::prelude::*;

fn main() -> Result<()> {
    let feed = datasets::l3_equity_feed()?;
    let run_bars = feed.resample(BarSpec::Volume {
        lots_per_bar: LotQty(250),
    });

    let strategy = StrategySpec::avellaneda_stoikov()
        .risk_aversion(0.05)
        .volatility_ticks(2.0)
        .quote_lots(20)
        .max_inventory_lots(200)
        .hysteresis_ticks(1)
        .build()?;

    let risk = RiskPolicy::builder()
        .max_order_lots(250)
        .max_position_lots(1_000)
        .price_collar_whole_bps(150)
        .build()?;

    let replay = feed
        .replay(strategy)
        .latency(LatencyProfile::colocated_micros())
        .queue_model(QueueDepletionModel::ExactL3Fifo)
        .risk_policy(risk)
        .build()?;

    let mut out = std::io::stdout().lock();
    writeln!(
        out,
        "Resampled {} volume bars from {} L3 events",
        run_bars.len(),
        feed.events().len()
    )
    .map_err(|e| Error::invalid("stdout", e.to_string()))?;
    writeln!(out, "{replay}").map_err(|e| Error::invalid("stdout", e.to_string()))?;
    Ok(())
}
