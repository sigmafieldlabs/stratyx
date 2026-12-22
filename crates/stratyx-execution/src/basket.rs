//! Coupled Multi-Asset Cross-Impact Matrix Almgren–Chriss portfolio basket execution solver (`U4`).
//!
//! Solves the $K$-asset boundary-value problem
//! $$\mathbf{H} \ddot{\mathbf{x}}(t) = \lambda \boldsymbol{\Sigma} \mathbf{x}(t), \qquad \mathbf{x}(0) = \mathbf{X}_0, \quad \mathbf{x}(T) = \mathbf{0}$$
//! via Cholesky whitening of the temporary cross-impact matrix $\mathbf{H}$ and symmetric
//! eigendecomposition of $\lambda \mathbf{L}^{-1} \boldsymbol{\Sigma} (\mathbf{L}^{-1})^\top$,
//! automatically capturing dynamic cross-asset variance hedging during liquidation.

use nalgebra::{DMatrix, DVector, SymmetricEigen};
use serde::{Deserialize, Serialize};
use stratyx_core::{Error, Result};

/// Coupled multi-asset portfolio liquidation specification (`U4`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct MultiAssetAcSpec {
    /// Initial signed asset holdings $\mathbf{X}_0 \in \mathbb{R}^K$ (`> 0` long to sell, `< 0` short to buy,
    /// `0.0` available liquid hedge instrument).
    pub initial_quantities: Vec<f64>,
    /// Total liquidation horizon $T > 0$ (seconds).
    pub horizon_sec: f64,
    /// Number of discrete execution intervals $N \ge 1$.
    pub steps: usize,
    /// Mean-variance risk-aversion parameter $\lambda \ge 0$.
    pub risk_aversion: f64,
    /// Row-major $K \times K$ symmetric positive-definite temporary cross-impact matrix $\mathbf{H}$
    /// (instantaneous slippage cost rate $\dot{\mathbf{x}}^\top \mathbf{H} \dot{\mathbf{x}}$).
    pub temp_impact_matrix: Vec<f64>,
    /// Row-major $K \times K$ symmetric positive-semidefinite return covariance matrix $\boldsymbol{\Sigma}$
    /// (dollar variance rate $\mathbf{x}^\top \boldsymbol{\Sigma} \mathbf{x}$ per second).
    pub covariance_matrix: Vec<f64>,
    /// Optional row-major $K \times K$ permanent cross-impact matrix $\boldsymbol{\Gamma}$.
    pub perm_impact_matrix: Option<Vec<f64>>,
}

/// Optimal multi-asset basket inventory trajectory and cost-risk frontier metrics (`U4`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct MultiAssetAcSchedule {
    /// Number of basket assets $K$.
    pub n_assets: usize,
    /// Number of execution slices $N$.
    pub steps: usize,
    /// Row-major $(N + 1) \times K$ remaining signed inventory matrix $\mathbf{x}(t_j)$
    /// (`row 0 == initial_quantities`, `row N == [0.0; K]`).
    pub inventory_matrix: Vec<f64>,
    /// Row-major $N \times K$ signed slice trade list $\mathbf{u}_j = \mathbf{x}(t_j) - \mathbf{x}(t_{j+1})$
    /// (`> 0` sell slice, `< 0` buy slice).
    pub trade_list_matrix: Vec<f64>,
    /// Expected total temporary + permanent execution impact cost in quote currency.
    pub expected_impact_cost: f64,
    /// Integrated trajectory variance $\sum_{j=0}^{N-1} \mathbf{x}_j^\top \boldsymbol{\Sigma} \mathbf{x}_j \Delta t$.
    pub execution_variance: f64,
}

/// Computes the exact coupled Multi-Asset Cross-Impact Almgren–Chriss portfolio liquidation
/// trajectory (`U4`).
///
/// # Errors
///
/// Returns [`Error::Validation`] if dimensions mismatch, `horizon_sec <= 0`, `steps == 0`,
/// `temp_impact_matrix` is not symmetric positive-definite, or `covariance_matrix` is invalid.
pub fn multi_asset_almgren_chriss_schedule(
    spec: &MultiAssetAcSpec,
) -> Result<MultiAssetAcSchedule> {
    let k = spec.initial_quantities.len();
    if k == 0 || spec.steps == 0 || !(spec.horizon_sec > 0.0 && spec.horizon_sec.is_finite()) {
        return Err(Error::invalid(
            "basket_ac.shape",
            "requires non-empty initial_quantities, steps >= 1, and horizon_sec > 0",
        ));
    }
    if !(spec.risk_aversion >= 0.0 && spec.risk_aversion.is_finite()) {
        return Err(Error::invalid(
            "basket_ac.risk_aversion",
            "risk_aversion must be finite and >= 0",
        ));
    }
    if spec.temp_impact_matrix.len() != k * k || spec.covariance_matrix.len() != k * k {
        return Err(Error::invalid(
            "basket_ac.matrices",
            "temp_impact_matrix and covariance_matrix must have length K * K",
        ));
    }
    if let Some(perm) = &spec.perm_impact_matrix
        && perm.len() != k * k
    {
        return Err(Error::invalid(
            "basket_ac.perm_impact",
            "perm_impact_matrix must have length K * K",
        ));
    }

    let h_raw = DMatrix::from_row_slice(k, k, &spec.temp_impact_matrix);
    let sig_raw = DMatrix::from_row_slice(k, k, &spec.covariance_matrix);
    if (&h_raw - h_raw.transpose()).amax() > 1e-8 {
        return Err(Error::invalid(
            "basket_ac.temp_impact_symmetry",
            "temp_impact_matrix H must be symmetric",
        ));
    }
    let h_mat = (&h_raw + h_raw.transpose()) * 0.5;
    let sig_mat = (&sig_raw + sig_raw.transpose()) * 0.5;

    let Some(chol_h) = h_mat.clone().cholesky() else {
        return Err(Error::invalid(
            "basket_ac.temp_impact_spd",
            "temp_impact_matrix H must be symmetric positive-definite",
        ));
    };
    let l = chol_h.l();
    let Some(l_inv) = l.clone().try_inverse() else {
        return Err(Error::invalid(
            "basket_ac.cholesky",
            "Cholesky factor of H is singular",
        ));
    };
    let lt_inv = l_inv.transpose();

    // Symmetric PSD generalized operator M = lambda * L^-1 * Sigma * (L^-1)^T
    let m_op = (&l_inv * &sig_mat * &lt_inv) * spec.risk_aversion;
    let sym_m = (&m_op + m_op.transpose()) * 0.5;
    let eig = SymmetricEigen::new(sym_m);

    let x0 = DVector::from_column_slice(&spec.initial_quantities);
    // z0 = Q^T * L^T * X0
    let z0 = eig.eigenvectors.transpose() * (l.transpose() * &x0);
    let transform_back = &lt_inv * &eig.eigenvectors;

    let dt = spec.horizon_sec / (spec.steps as f64);
    let mut inventory_matrix = Vec::with_capacity((spec.steps + 1) * k);
    inventory_matrix.extend_from_slice(&spec.initial_quantities);

    for step in 1..spec.steps {
        let t_rem = (spec.horizon_sec - (step as f64) * dt).max(0.0);
        let mut z_t = DVector::<f64>::zeros(k);
        for mode in 0..k {
            let kappa = libm::sqrt(eig.eigenvalues[mode].max(0.0));
            let kt = kappa * spec.horizon_sec;
            let decay = if kt < 1e-6 {
                t_rem / spec.horizon_sec
            } else {
                libm::sinh(kappa * t_rem) / libm::sinh(kt)
            };
            z_t[mode] = z0[mode] * decay;
        }
        let x_t = &transform_back * z_t;
        inventory_matrix.extend(x_t.iter().copied());
    }
    inventory_matrix.resize((spec.steps + 1) * k, 0.0);

    let mut trade_list_matrix = Vec::with_capacity(spec.steps * k);
    let mut temp_cost = 0.0_f64;
    let mut exec_var = 0.0_f64;

    for j in 0..spec.steps {
        let x_cur = DVector::from_column_slice(&inventory_matrix[j * k..(j + 1) * k]);
        let x_nxt = DVector::from_column_slice(&inventory_matrix[(j + 1) * k..(j + 2) * k]);
        let trade = &x_cur - &x_nxt;
        let rate = &trade / dt;
        temp_cost += rate.dot(&(&h_mat * &rate)) * dt;
        exec_var += x_cur.dot(&(&sig_mat * &x_cur)) * dt;
        trade_list_matrix.extend(trade.iter().copied());
    }

    let perm_cost = if let Some(perm) = &spec.perm_impact_matrix {
        let g_mat = DMatrix::from_row_slice(k, k, perm);
        0.5 * x0.dot(&(&g_mat * &x0))
    } else {
        0.0
    };

    Ok(MultiAssetAcSchedule {
        n_assets: k,
        steps: spec.steps,
        inventory_matrix,
        trade_list_matrix,
        expected_impact_cost: temp_cost + perm_cost,
        execution_variance: exec_var,
    })
}

#[cfg(test)]
mod tests {
    use stratyx_core::Result;

    use crate::basket::{MultiAssetAcSpec, multi_asset_almgren_chriss_schedule};

    #[test]
    fn matrix_almgren_chriss_dynamically_cross_hedges_illiquid_asset_with_liquid_etf() -> Result<()>
    {
        // Asset 0: Illiquid single stock (X0 = +10_000 shares, high temp impact H_00 = 0.05)
        // Asset 1: Highly correlated (rho = 0.90) ultra-liquid ETF (X0 = 0 shares!, tiny temp impact H_11 = 0.0005)
        // Under risk aversion lambda > 0, optimal coupled liquidation temporarily SHORT-SELLS Asset 1
        // (creating x_1(t) < 0 in interior slices!) to hedge Asset 0 variance, then buys Asset 1 back to 0 at T!
        let spec = MultiAssetAcSpec {
            initial_quantities: vec![10_000.0, 0.0],
            horizon_sec: 1_800.0,
            steps: 12,
            risk_aversion: 1e-4,
            temp_impact_matrix: vec![
                0.0500, 0.0000, //
                0.0000, 0.0005,
            ],
            covariance_matrix: vec![
                0.040, 0.036, //
                0.036, 0.040,
            ],
            perm_impact_matrix: None,
        };

        let sched = multi_asset_almgren_chriss_schedule(&spec)?;
        assert_eq!(sched.inventory_matrix.len(), 13 * 2);
        // Terminal boundary x(T) == [0, 0]
        assert!(sched.inventory_matrix[12 * 2].abs() < 1e-9);
        assert!(sched.inventory_matrix[12 * 2 + 1].abs() < 1e-9);
        // Interior cross-hedging: liquid ETF inventory becomes strictly negative mid-schedule!
        let mid_etf_holding = sched.inventory_matrix[3 * 2 + 1];
        assert!(mid_etf_holding < -500.0);
        assert!(sched.expected_impact_cost > 0.0);
        assert!(sched.execution_variance > 0.0);
        Ok(())
    }
}
