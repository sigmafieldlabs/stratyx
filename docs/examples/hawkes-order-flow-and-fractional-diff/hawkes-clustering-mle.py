from stratyx import fit_hawkes

offsets_ns = (0, 7_812_500, 15_625_000, 31_250_000)
ts_ns = [
    c * 1_000_000_000 + off
    for c in range(32)
    for off in offsets_ns
]

fit = fit_hawkes(ts_ns)
print(
    f"baseline_mu={fit['mu']:.4f} "
    f"| excitation_alpha={fit['alpha']:.4f}"
)
print(
    f"decay_beta={fit['beta']:.4f} "
    f"| branching_ratio={fit['branching_ratio']:.4f}"
)
print(f"log_likelihood={fit['log_likelihood']:.2f}")
