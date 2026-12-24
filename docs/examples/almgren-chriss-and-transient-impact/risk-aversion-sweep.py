from stratyx import (
    ExecMethod,
    almgren_chriss_schedule,
    datasets,
)

for lam in (1e-6, 1e-4, 5e-4):
    inv = almgren_chriss_schedule(
        50_000.0, 30.0, 6, 0.14, 2.5e-5, lam
    )
    first_pct = ((inv[0] - inv[1]) / inv[0]) * 100.0
    print(
        f"lambda={lam:.0e} | slice1={first_pct:5.1f}% "
        f"| mid_inv={inv[3]:7.0f}"
    )

feed = datasets.l3_equity_feed()
mandate = datasets.execution_mandate()
cmp = feed.compare_execution(
    mandate,
    [
        ExecMethod.almgren_chriss(1e-6, 0.0),
        ExecMethod.almgren_chriss(1e-4, 0.0),
        ExecMethod.almgren_chriss(5e-4, 0.0),
    ],
)
print(cmp)
cmp.show()
