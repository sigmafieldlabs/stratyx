use stratyx::prelude::*;

fn main() -> Result<()> {
    let feed = datasets::l3_equity_feed()?;
    let clocks = [
        (
            "VolumeImbalance(250)",
            BarSpec::VolumeImbalance {
                abs_volume_imbalance: LotQty(250),
            },
        ),
        (
            "TickRun(3)",
            BarSpec::TickRun {
                run_trades_threshold: 3,
            },
        ),
    ];

    for (label, spec) in clocks {
        let bars = feed.resample(spec);
        let tot_tr: u32 = bars.iter().map(|b| b.trade_count).sum();
        let mean_tr = (tot_tr as f64) / (bars.len() as f64);
        let sv0 = bars[0].signed_volume.0;
        let last_px = (bars[bars.len() - 1].close.0 as f64) / 100.0;
        println!(
            "{label}: {} bars | mean {mean_tr:.1} trades \
             | bar0 signed {sv0} | last ${last_px:.2}",
            bars.len()
        );
    }
    Ok(())
}
