//! Criterion benchmarks for `stratyx-sim` vectorised multi-asset parameter sweeps and
//! walk-forward validation folds.

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use stratyx_core::Bps;
use stratyx_sim::{
    MultiAssetVectorBacktest, ValidationSplitMode, VectorBacktestConfig, evaluate_vector_sweep,
    run_walk_forward_validation,
};

fn vector_parameter_sweep(criterion: &mut Criterion) {
    let n_periods = 252_usize;
    let n_assets = 8_usize;
    let mut returns = vec![0.0_f64; n_periods * n_assets];
    for t in 0..n_periods {
        for a in 0..n_assets {
            let phase = ((t * 7 + a * 13) % 29) as f64 - 14.0;
            returns[t * n_assets + a] = phase * 0.0008;
        }
    }
    let candidates: Vec<Vec<f64>> = (0..24_usize)
        .map(|k| {
            let scale = 0.05 + (k as f64) * 0.02;
            (0..(n_periods * n_assets))
                .map(|idx| if (idx + k) % 2 == 0 { scale } else { -scale })
                .collect()
        })
        .collect();

    let vcfg = VectorBacktestConfig {
        initial_equity: 1_000_000.0,
        linear_cost_bps: Bps::from_whole_bps(4),
        sqrt_impact_coeff: 0.35,
    };
    let spec = MultiAssetVectorBacktest {
        initial_equity: 1_000_000.0,
        periods_per_year: 252.0,
        linear_cost_bps: Bps::from_whole_bps(4),
        sqrt_impact_y: 0.35,
        asset_volatilities: vec![0.015; n_assets],
        asset_adv_notional: vec![50_000_000.0; n_assets],
        carry_cost_per_period: vec![0.0; n_assets],
    };

    criterion.bench_function("vector_sweep_24_candidates_2016_steps", |bencher| {
        bencher.iter(|| {
            black_box(evaluate_vector_sweep(
                &vcfg,
                black_box(&candidates),
                black_box(&returns),
            ))
        });
    });

    criterion.bench_function("rolling_walk_forward_24_candidates_252x8", |bencher| {
        bencher.iter(|| {
            black_box(run_walk_forward_validation(
                &spec,
                ValidationSplitMode::RollingWalkForward {
                    train_periods: 63,
                    test_periods: 21,
                },
                n_periods,
                n_assets,
                black_box(&candidates),
                black_box(&returns),
            ))
        });
    });
}

criterion_group!(sim_benches, vector_parameter_sweep);
criterion_main!(sim_benches);
