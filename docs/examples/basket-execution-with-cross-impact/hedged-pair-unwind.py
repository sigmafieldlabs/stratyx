import math
from stratyx import OrderMandate

syms = ["AAPL", "MSFT", "NVDA"]
h_mat = [
    0.030, 0.008, 0.010,
    0.008, 0.026, 0.009,
    0.010, 0.009, 0.042,
]
cov_mat = [
    0.022, 0.015, 0.019,
    0.015, 0.018, 0.016,
    0.019, 0.016, 0.036,
]

unhedged = OrderMandate.solve_basket(
    syms,
    initial_quantities=[12_000.0, 0.0, 0.0],
    temp_impact_matrix=h_mat,
    covariance_matrix=cov_mat,
    horizon_sec=900.0,
    steps=6,
    risk_aversion=1e-4,
)
hedged = OrderMandate.solve_basket(
    syms,
    initial_quantities=[12_000.0, -7_500.0, -4_500.0],
    temp_impact_matrix=h_mat,
    covariance_matrix=cov_mat,
    horizon_sec=900.0,
    steps=6,
    risk_aversion=1e-4,
)
print(
    f"unhedged_std=${math.sqrt(unhedged.execution_variance):.2f} "
    f"| hedged_std=${math.sqrt(hedged.execution_variance):.2f}"
)
print(hedged)
hedged.show()
