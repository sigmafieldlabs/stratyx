use stratyx::prelude::*;
use stratyx::signals::fit_hawkes_mle;

fn main() -> Result<()> {
    let offsets_ns = [0_u64, 7_812_500, 15_625_000, 31_250_000];
    let mut ts_ns = Vec::with_capacity(128);
    for c in 0..32_u64 {
        for off in offsets_ns {
            ts_ns.push(UnixNanos(c * 1_000_000_000 + off));
        }
    }

    let fit = fit_hawkes_mle(&ts_ns)?;
    println!(
        "baseline_mu={:.4} | excitation_alpha={:.4}",
        fit.mu, fit.alpha
    );
    println!(
        "decay_beta={:.4} | branching_ratio={:.4}",
        fit.beta, fit.branching_ratio
    );
    println!("log_likelihood={:.2}", fit.log_likelihood);
    Ok(())
}
