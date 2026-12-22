//! Post-trade Perold (1988) 4-component Implementation Shortfall waterfall, MiFID II Best-Execution
//! venue scorecards, and streaming multi-horizon adverse-selection markout wheel.

use std::io::Write as _;

use stratyx::analytics::StreamingMarkoutWheel;
use stratyx::prelude::*;

fn main() -> Result<()> {
    let tca_run = datasets::sample_fills_tca()?;

    let mut wheel = StreamingMarkoutWheel::new(vec![1_000_000, 100_000_000, 1_000_000_000])?;
    wheel.record_fill(UnixNanos(1_000), Side::Buy, 200.0, 184.98, 185.00, -0.40);
    wheel.on_mid_tick(UnixNanos(2_000_000), 185.01);
    wheel.on_mid_tick(UnixNanos(150_000_000), 185.03);
    wheel.on_mid_tick(UnixNanos(1_200_000_000), 185.02);
    let profile = wheel.summary();

    let mut out = std::io::stdout().lock();
    writeln!(out, "{tca_run}").map_err(|e| Error::invalid("stdout", e.to_string()))?;
    writeln!(
        out,
        "Streaming Markout Instantaneous Edge: {:+.2} bps ({} horizons)",
        profile.instantaneous_edge_bps,
        profile.curve.len()
    )
    .map_err(|e| Error::invalid("stdout", e.to_string()))?;
    Ok(())
}
