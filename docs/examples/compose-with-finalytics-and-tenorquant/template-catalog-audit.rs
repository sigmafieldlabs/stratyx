use stratyx::prelude::*;

fn main() -> Result<()> {
    let templates = canonical_strategy_templates();
    let archetypes = [
        ("agency_execution", StrategyArchetype::AgencyExecution),
        ("market_making", StrategyArchetype::MarketMaking),
        ("proprietary_alpha", StrategyArchetype::ProprietaryAlpha),
        ("machine_learning", StrategyArchetype::MachineLearning),
    ];
    let speeds = [
        ("HFT", SpeedRegime::Hft),
        ("MFT", SpeedRegime::Mft),
        ("LFT", SpeedRegime::Lft),
    ];

    println!("Canonical templates: {}", templates.len());
    for (name, arch) in archetypes {
        let cnt = templates.iter().filter(|t| t.archetype == arch).count();
        println!("  archetype {name:<18}: {cnt}");
    }
    let speed_summary = speeds
        .iter()
        .map(|(lbl, sp)| {
            let cnt = templates.iter().filter(|t| t.speed == *sp).count();
            format!("{lbl}={cnt}")
        })
        .collect::<Vec<_>>()
        .join(" ");
    println!("  speeds {speed_summary}");

    for idx in [0_usize, 2, 5, 14] {
        let t = &templates[idx];
        let sp = match t.speed {
            SpeedRegime::Hft => "HFT",
            SpeedRegime::Mft => "MFT",
            SpeedRegime::Lft => "LFT",
        };
        println!(
            "[{sp}] {:<34} params={} assets={}",
            t.id,
            t.params.len(),
            t.asset_classes.len(),
        );
    }
    Ok(())
}
