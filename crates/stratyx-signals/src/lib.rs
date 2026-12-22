//! Quantitative alpha, market microstructure, econometrics, and zero-GIL machine-learning kernels
//! (`P4`: `SG01`–`SG03`):
//! - **Microstructure (`SG01`):** L1 & depth-weighted Multi-Level `OFI`, online Kyle's $\lambda$,
//!   Roll implied effective spread, univariate & multi-dimensional exponential Hawkes processes,
//!   and `VPIN` flow-toxicity trackers;
//! - **Technical & Asynchronous Time-Series (`SG02`):** Continuous-time `IrregularEwma`,
//!   Hayashi–Yoshida (2005) asynchronous overlap covariance/correlation (solving the Epps effect),
//!   streaming RSI/ATR, López de Prado fractional differentiation, and symmetric `CusumFilter`;
//! - **Econometrics & Cross-Sectional Factors (`SG02`–`SG03`):** Stack 2D Joseph-form Kalman
//!   filter, exact Ornstein–Uhlenbeck (`OU`) MLE calibration, pure-Rust cyclic-Jacobi `PcaFactorModel`
//!   eigenportfolio stat-arb, and sector/beta cross-sectional signal neutralization;
//! - **Embedded Pure-Rust Machine Learning (`SG03`):** Zero-skew `MicrostructureFeatureExtractor`,
//!   cache-flat `GbdtEnsemble` decision-tree scorer, and pure-Rust `NeuralSequenceModel`
//!   (`Conv1d` TCN/`DeepLOB` + `Dense` MLP) implementing [`ModelInference`] in native Rust & `wasm32`.

pub mod johansen;
pub mod microstructure;
pub mod ml;
#[cfg(feature = "onnx")]
pub mod onnx;
pub mod stat_arb;
pub mod technical;

pub use johansen::{JohansenCointegrationResult, fit_johansen_cointegration};
pub use microstructure::{
    HawkesIntensity, HawkesMleFit, MultiHawkesProcess, MultiLevelOfi, OnlineKyleLambda,
    OrderFlowImbalance, VpinTracker, fit_hawkes_mle, roll_implied_spread,
};
pub use ml::{
    ActivationKind, DenseLayerSpec, FeatureVector, GbdtEnsemble, GbdtNode, GbdtTree, LinearScorer,
    MicrostructureFeatureExtractor, ModelInference, NeuralSequenceModel, TemporalConv1dSpec,
};
#[cfg(feature = "onnx")]
pub use onnx::OnnxModel;
pub use stat_arb::{
    KalmanPairFilter, OuParameters, PcaFactorModel, fit_ornstein_uhlenbeck,
    neutralize_cross_section,
};
pub use technical::{
    CusumFilter, HayashiYoshidaCovariance, IrregularEwma, StreamingAtr, StreamingRsi,
    fractional_diff_weights,
};
