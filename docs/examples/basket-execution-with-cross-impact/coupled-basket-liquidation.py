import math
from stratyx import OrderMandate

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

run = OrderMandate.solve_basket(
    ["AAPL", "MSFT", "NVDA"],
    initial_quantities=[12_000.0, 8_000.0, 15_000.0],
    temp_impact_matrix=h_mat,
    covariance_matrix=cov_mat,
    horizon_sec=900.0,
    steps=6,
    risk_aversion=1e-4,
)
print(run)
run.show()

risk_std = math.sqrt(run.execution_variance)
print(
    f"impact=${run.expected_impact_cost:.2f} "
    f"| risk_std=${risk_std:.2f}"
)
