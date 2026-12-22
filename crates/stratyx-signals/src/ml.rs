//! Zero-GIL, WebAssembly-compatible machine-learning pipelines and inference engines (`SG03`):
//! - [`MicrostructureFeatureExtractor`]: zero-skew 8-feature streaming microstructure pipeline;
//! - [`GbdtEnsemble`]: cache-flat pure-Rust Gradient Boosted Decision Tree scorer (LightGBM / XGBoost);
//! - [`NeuralSequenceModel`]: pure-Rust causal 1D Temporal Convolution (`DeepLOB` / TCN) + Multi-Layer
//!   Perceptron (`MLP`) evaluator executing exported weights natively and in `wasm32`.

use serde::{Deserialize, Serialize};
use stratyx_book::TopOfBook;
use stratyx_core::{Error, Result, UnixNanos};

use crate::microstructure::{HawkesIntensity, OrderFlowImbalance, VpinTracker};
use crate::technical::IrregularEwma;

/// Borrowed contiguous feature slice passed into embedded ML inference engines with zero copies.
#[derive(Debug, Clone, Copy)]
pub struct FeatureVector<'a> {
    values: &'a [f64],
}

impl<'a> FeatureVector<'a> {
    /// Wraps a finite feature slice.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `values` is empty or contains `NaN` / `Inf`.
    pub fn new(values: &'a [f64]) -> Result<Self> {
        if values.is_empty() {
            return Err(Error::invalid(
                "ml.features",
                "feature vector cannot be empty",
            ));
        }
        if values.iter().any(|v| !v.is_finite()) {
            return Err(Error::invalid(
                "ml.features",
                "feature vector contains NaN or infinite values",
            ));
        }
        Ok(Self { values })
    }

    /// Returns the underlying feature slice.
    #[must_use]
    pub const fn as_slice(&self) -> &'a [f64] {
        self.values
    }
}

/// Unified pure-Rust model inference trait implemented by linear models, [`GbdtEnsemble`], and
/// [`NeuralSequenceModel`] without a Python interpreter in the hot loop.
pub trait ModelInference {
    /// Expected input feature dimensionality.
    fn input_dim(&self) -> usize;

    /// Evaluates the model on `features` and writes predictions into `out_scores`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if dimensions mismatch.
    fn predict(&self, features: FeatureVector<'_>, out_scores: &mut [f64]) -> Result<()>;
}

/// Deterministic allocation-free linear ridge/lasso alpha scorer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct LinearScorer {
    weights: Vec<f64>,
    bias: f64,
}

impl LinearScorer {
    /// Constructs a [`LinearScorer`] with non-empty `weights` and `bias`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `weights` is empty.
    pub fn new(weights: Vec<f64>, bias: f64) -> Result<Self> {
        if weights.is_empty() {
            return Err(Error::invalid("ml.weights", "weights cannot be empty"));
        }
        Ok(Self { weights, bias })
    }
}

impl ModelInference for LinearScorer {
    fn input_dim(&self) -> usize {
        self.weights.len()
    }

    fn predict(&self, features: FeatureVector<'_>, out_scores: &mut [f64]) -> Result<()> {
        let slice = features.as_slice();
        if slice.len() != self.weights.len() || out_scores.is_empty() {
            return Err(Error::invalid(
                "ml.predict",
                "feature length must equal model input_dim and out_scores must be non-empty",
            ));
        }
        let dot: f64 = slice
            .iter()
            .zip(self.weights.iter())
            .map(|(x, w)| x * w)
            .sum();
        out_scores[0] = dot + self.bias;
        Ok(())
    }
}

/// Single node inside a cache-flat [`GbdtTree`] (`is_leaf == true` emits `leaf_value`; otherwise
/// branches to `left_child` when `features[feature_index] <= threshold`, else `right_child`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct GbdtNode {
    /// `true` if this node is a terminal leaf.
    pub is_leaf: bool,
    /// Input feature index tested at split nodes.
    pub feature_index: usize,
    /// Numerical split threshold.
    pub threshold: f64,
    /// Left child index inside `GbdtTree::nodes` (`<= threshold`).
    pub left_child: usize,
    /// Right child index inside `GbdtTree::nodes` (`> threshold`).
    pub right_child: usize,
    /// Leaf output score when `is_leaf == true`.
    pub leaf_value: f64,
}

/// Contiguous array-backed decision tree inside a [`GbdtEnsemble`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct GbdtTree {
    /// Pre-order or BFS node table with root at index `0`.
    pub nodes: Vec<GbdtNode>,
}

impl GbdtTree {
    fn eval(&self, x: &[f64]) -> f64 {
        if self.nodes.is_empty() {
            return 0.0;
        }
        let mut idx = 0_usize;
        // Guard depth by `nodes.len()` so malformed cyclic indices can never infinite-loop!
        for _ in 0..self.nodes.len() {
            let Some(node) = self.nodes.get(idx) else {
                break;
            };
            if node.is_leaf {
                return node.leaf_value;
            }
            let val = x.get(node.feature_index).copied().unwrap_or(0.0);
            idx = if val <= node.threshold {
                node.left_child
            } else {
                node.right_child
            };
        }
        0.0
    }
}

/// Pure-Rust Gradient Boosted Decision Tree (`GBDT`) forest inference engine (`0` allocations).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct GbdtEnsemble {
    /// Expected input feature count.
    pub num_features: usize,
    /// Additive base margin score.
    pub base_score: f64,
    /// If `true`, applies logistic sigmoid $\sigma(z) = 1 / (1 + e^{-z})$ to raw margin sum.
    pub apply_sigmoid: bool,
    /// Boosted decision trees.
    pub trees: Vec<GbdtTree>,
}

impl GbdtEnsemble {
    /// Validates and builds a [`GbdtEnsemble`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if `num_features == 0` or any tree split index exceeds `num_features`.
    pub fn new(
        num_features: usize,
        base_score: f64,
        apply_sigmoid: bool,
        trees: Vec<GbdtTree>,
    ) -> Result<Self> {
        if num_features == 0 || trees.is_empty() {
            return Err(Error::invalid(
                "gbdt.spec",
                "requires num_features >= 1 and at least one tree",
            ));
        }
        for tree in &trees {
            if tree.nodes.is_empty() {
                return Err(Error::invalid("gbdt.tree", "tree nodes cannot be empty"));
            }
            for node in &tree.nodes {
                if !node.is_leaf
                    && (node.feature_index >= num_features
                        || node.left_child >= tree.nodes.len()
                        || node.right_child >= tree.nodes.len())
                {
                    return Err(Error::invalid(
                        "gbdt.node",
                        "split node feature_index or child index out of bounds",
                    ));
                }
            }
        }
        Ok(Self {
            num_features,
            base_score,
            apply_sigmoid,
            trees,
        })
    }
}

impl ModelInference for GbdtEnsemble {
    fn input_dim(&self) -> usize {
        self.num_features
    }

    fn predict(&self, features: FeatureVector<'_>, out_scores: &mut [f64]) -> Result<()> {
        let x = features.as_slice();
        if x.len() != self.num_features || out_scores.is_empty() {
            return Err(Error::invalid(
                "gbdt.predict",
                "feature dimension mismatch or empty out_scores",
            ));
        }
        let mut raw = self.base_score;
        for t in &self.trees {
            raw += t.eval(x);
        }
        out_scores[0] = if self.apply_sigmoid {
            1.0 / (1.0 + libm::exp(-raw))
        } else {
            raw
        };
        Ok(())
    }
}

/// Elementwise activation function applied after neural layers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum ActivationKind {
    /// Linear identity ($x$).
    Linear,
    /// Rectified Linear Unit ($\max(0, x)$).
    Relu,
    /// Hyperbolic tangent ($\tanh(x)$).
    Tanh,
    /// Logistic sigmoid ($1 / (1 + e^{-x})$).
    Sigmoid,
    /// Gaussian Error Linear Unit (`GELU`) exact `erf` form.
    Gelu,
}

impl ActivationKind {
    #[inline]
    fn apply(self, x: f64) -> f64 {
        match self {
            Self::Linear => x,
            Self::Relu => x.max(0.0),
            Self::Tanh => libm::tanh(x),
            Self::Sigmoid => 1.0 / (1.0 + libm::exp(-x)),
            Self::Gelu => 0.5 * x * (1.0 + libm::erf(x / core::f64::consts::SQRT_2)),
        }
    }
}

/// Optional causal 1D Temporal Convolution front-end (`DeepLOB` / TCN) operating over a flattened
/// `seq_len × in_channels` input window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct TemporalConv1dSpec {
    /// Input sequence time steps $L \ge \text{kernel\_size}$.
    pub seq_len: usize,
    /// Features per time step $C_{\text{in}} \ge 1$.
    pub in_channels: usize,
    /// Output convolution filters $C_{\text{out}} \ge 1$.
    pub out_channels: usize,
    /// Temporal kernel width $K \ge 1$.
    pub kernel_size: usize,
    /// Row-major weights `[out_channels, kernel_size, in_channels]`.
    pub weights: Vec<f64>,
    /// Filter biases `[out_channels]`.
    pub bias: Vec<f64>,
    /// Filter activation.
    pub activation: ActivationKind,
}

/// Fully connected dense neural layer (`y = act(W x + b)`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct DenseLayerSpec {
    /// Input vector length.
    pub in_dim: usize,
    /// Output vector length.
    pub out_dim: usize,
    /// Row-major weight matrix `[out_dim, in_dim]`.
    pub weights: Vec<f64>,
    /// Bias vector `[out_dim]`.
    pub bias: Vec<f64>,
    /// Activation function.
    pub activation: ActivationKind,
}

/// Pure-Rust Temporal-Conv1D + Multi-Layer Perceptron (`DeepLOB` / TCN / MLP) inference model
/// running identically in native Rust and `wasm32-unknown-unknown` without C++ ONNX/Protobuf deps.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct NeuralSequenceModel {
    conv_front_end: Option<TemporalConv1dSpec>,
    dense_layers: Vec<DenseLayerSpec>,
    expected_input_dim: usize,
    output_dim: usize,
}

impl NeuralSequenceModel {
    /// Validates all tensor shapes and constructs a [`NeuralSequenceModel`].
    ///
    /// When `conv_front_end` is `Some`, global last-step causal pooling feeds `out_channels` into
    /// `dense_layers[0]`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Validation`] if layer dimensions or weight buffer lengths mismatch.
    pub fn new(
        conv_front_end: Option<TemporalConv1dSpec>,
        dense_layers: Vec<DenseLayerSpec>,
    ) -> Result<Self> {
        if dense_layers.is_empty() {
            return Err(Error::invalid(
                "neural.dense_layers",
                "at least one DenseLayerSpec is required",
            ));
        }
        let (expected_input_dim, mut cur_dim) = match &conv_front_end {
            None => (dense_layers[0].in_dim, dense_layers[0].in_dim),
            Some(c) => {
                if c.seq_len == 0
                    || c.in_channels == 0
                    || c.out_channels == 0
                    || c.kernel_size == 0
                    || c.kernel_size > c.seq_len
                {
                    return Err(Error::invalid("neural.conv1d", "invalid Conv1d dimensions"));
                }
                if c.weights.len() != c.out_channels * c.kernel_size * c.in_channels
                    || c.bias.len() != c.out_channels
                {
                    return Err(Error::invalid(
                        "neural.conv1d_weights",
                        "Conv1d weight or bias buffer length mismatch",
                    ));
                }
                (c.seq_len * c.in_channels, c.out_channels)
            }
        };

        for layer in &dense_layers {
            if layer.in_dim == 0
                || layer.out_dim == 0
                || layer.in_dim != cur_dim
                || layer.weights.len() != layer.out_dim * layer.in_dim
                || layer.bias.len() != layer.out_dim
            {
                return Err(Error::invalid(
                    "neural.dense_shape",
                    "DenseLayerSpec dimensions or weights length mismatch",
                ));
            }
            cur_dim = layer.out_dim;
        }

        Ok(Self {
            conv_front_end,
            dense_layers,
            expected_input_dim,
            output_dim: cur_dim,
        })
    }

    /// Output score dimensionality.
    #[must_use]
    pub const fn output_dim(&self) -> usize {
        self.output_dim
    }
}

impl ModelInference for NeuralSequenceModel {
    fn input_dim(&self) -> usize {
        self.expected_input_dim
    }

    fn predict(&self, features: FeatureVector<'_>, out_scores: &mut [f64]) -> Result<()> {
        let x = features.as_slice();
        if x.len() != self.expected_input_dim || out_scores.len() < self.output_dim {
            return Err(Error::invalid(
                "neural.predict",
                "feature length or out_scores capacity mismatch",
            ));
        }

        let mut hidden: Vec<f64> = if let Some(conv) = &self.conv_front_end {
            // Evaluate causal last-timestep Conv1d window `[seq_len - kernel_size .. seq_len]`
            let start_t = conv.seq_len - conv.kernel_size;
            let mut conv_out = vec![0.0_f64; conv.out_channels];
            for oc in 0..conv.out_channels {
                let mut sum = conv.bias[oc];
                for kt in 0..conv.kernel_size {
                    let in_t = start_t + kt;
                    let w_off = (oc * conv.kernel_size + kt) * conv.in_channels;
                    let x_off = in_t * conv.in_channels;
                    for ic in 0..conv.in_channels {
                        sum += conv.weights[w_off + ic] * x[x_off + ic];
                    }
                }
                conv_out[oc] = conv.activation.apply(sum);
            }
            conv_out
        } else {
            x.to_vec()
        };

        for layer in &self.dense_layers {
            let mut next = vec![0.0_f64; layer.out_dim];
            for r in 0..layer.out_dim {
                let row = &layer.weights[r * layer.in_dim..(r + 1) * layer.in_dim];
                let dot: f64 = row.iter().zip(hidden.iter()).map(|(w, h)| w * h).sum();
                next[r] = layer.activation.apply(dot + layer.bias[r]);
            }
            hidden = next;
        }

        out_scores[..self.output_dim].copy_from_slice(&hidden);
        Ok(())
    }
}

/// Standardized zero-train-serve-skew 8-feature streaming microstructure extractor (`SG03`).
///
/// Produces `[queue_imbalance, microprice_tilt_bps, ofi_ewma, hawkes_intensity, vpin, fast_drift_bps, slow_drift_bps, spread_ticks]`.
#[derive(Debug, Clone)]
pub struct MicrostructureFeatureExtractor {
    ofi: OrderFlowImbalance,
    ofi_ewma: IrregularEwma,
    fast_mid: IrregularEwma,
    slow_mid: IrregularEwma,
    hawkes: HawkesIntensity,
    vpin: VpinTracker,
}

impl MicrostructureFeatureExtractor {
    /// Output feature dimensionality (`8`).
    pub const FEATURE_DIM: usize = 8;

    /// Builds a default calibrated [`MicrostructureFeatureExtractor`].
    ///
    /// # Errors
    ///
    /// Propagates parameter validation errors.
    pub fn standard() -> Result<Self> {
        Ok(Self {
            ofi: OrderFlowImbalance::new(),
            ofi_ewma: IrregularEwma::new(0.5)?,
            fast_mid: IrregularEwma::new(1.0)?,
            slow_mid: IrregularEwma::new(15.0)?,
            hawkes: HawkesIntensity::new(1.0, 0.5, 2.0)?,
            vpin: VpinTracker::new(1_000.0, 0.1)?,
        })
    }

    /// Updates state on a `TopOfBook` event at `ts` and returns the canonical 8-feature array.
    pub fn on_bbo(&mut self, ts: UnixNanos, bbo: TopOfBook, is_trade_event: bool) -> [f64; 8] {
        let mid = bbo.mid_ticks().max(1e-9);
        let micro = bbo.microprice_ticks();
        let micro_tilt_bps = ((micro - mid) / mid) * 10_000.0;
        let raw_ofi = self.ofi.update(bbo) as f64;
        let ofi_smooth = self.ofi_ewma.update(ts, raw_ofi);
        let fast = self.fast_mid.update(ts, mid);
        let slow = self.slow_mid.update(ts, mid);
        let fast_drift_bps = ((mid - fast) / mid) * 10_000.0;
        let slow_drift_bps = ((fast - slow) / mid) * 10_000.0;
        let hawkes_val = if is_trade_event {
            self.hawkes.on_arrival(ts)
        } else {
            self.hawkes.intensity_at(ts)
        };
        [
            bbo.queue_imbalance(),
            micro_tilt_bps,
            ofi_smooth,
            hawkes_val,
            self.vpin.current(),
            fast_drift_bps,
            slow_drift_bps,
            bbo.spread_ticks() as f64,
        ]
    }
}

#[cfg(test)]
mod tests {
    use stratyx_core::{Result, UnixNanos};

    use crate::{
        ActivationKind, CusumFilter, DenseLayerSpec, FeatureVector, GbdtEnsemble, GbdtNode,
        GbdtTree, HayashiYoshidaCovariance, ModelInference, MultiHawkesProcess,
        NeuralSequenceModel, OnlineKyleLambda, PcaFactorModel, TemporalConv1dSpec,
        fit_ornstein_uhlenbeck, neutralize_cross_section, roll_implied_spread,
    };

    #[test]
    fn hayashi_yoshida_cusum_kyle_lambda_multi_hawkes_and_roll_spread_pass() -> Result<()> {
        // Asynchronous correlated random walk observed at irregular staggered intervals (10ns vs 13ns)!
        let mut latent = vec![0.0_f64; 2_500];
        let mut state = 0x9E37_79B9_7F4A_7C15_u64;
        for t in 1..latent.len() {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            let step = if (state >> 63) == 0 { 0.001 } else { -0.001 };
            latent[t] = latent[t - 1] + step;
        }
        let mut hy = HayashiYoshidaCovariance::new();
        for tx in (0..2_400).step_by(10) {
            hy.push_x(UnixNanos(tx as u64), latent[tx]);
        }
        for ty in (3..2_400).step_by(13) {
            hy.push_y(UnixNanos(ty as u64), latent[ty]);
        }
        let (_, _, cov, corr) = hy.compute();
        assert!(cov > 0.0 && corr > 0.90);

        let mut cusum = CusumFilter::new(5.0)?;
        assert_eq!(cusum.update(100.0), 0);
        assert_eq!(cusum.update(103.0), 0);
        assert_eq!(cusum.update(106.0), 1);

        let mut kl = OnlineKyleLambda::new(0.2)?;
        for k in 1..=20 {
            let ofi = (k as f64) * 10.0;
            let _ = kl.update(ofi, 0.05 * ofi);
        }
        assert!((kl.lambda() - 0.05).abs() < 1e-6);
        assert!(kl.r_squared() > 0.99);

        // Bid-ask bounce [+1, -1, +1, -1, +1, -1] => Roll spread > 1.5
        let bounce = [1.0, -1.0, 1.0, -1.0, 1.0, -1.0];
        assert!(roll_implied_spread(&bounce) > 1.5);

        let mut mh = MultiHawkesProcess::new(vec![1.0, 1.0], vec![0.4, 0.2, 0.2, 0.4], 2.0)?;
        let mut out_l = [0.0; 2];
        mh.on_event(0, UnixNanos(1_000), &mut out_l)?;
        assert!((out_l[0] - 1.4).abs() < 1e-12);
        assert!((out_l[1] - 1.2).abs() < 1e-12);
        Ok(())
    }

    #[test]
    fn ou_mle_pca_jacobi_neutralization_gbdt_and_tcn_neural_inference_pass() -> Result<()> {
        // Synthetic mean-reverting OU trajectory around theta = 10.0
        let series = [14.0, 12.0, 11.0, 10.5, 9.8, 10.1, 10.05, 9.95, 10.02];
        let ou = fit_ornstein_uhlenbeck(&series, 1.0)?;
        assert!(ou.kappa > 0.1);
        assert!((ou.theta - 10.0).abs() < 1.0);

        // 3 correlated assets driven by 1 common market factor + tiny idiosyncratic noise
        let returns = [
            0.010, 0.011, 0.009, // t=0
            -0.020, -0.019, -0.021, // t=1
            0.015, 0.014, 0.016, // t=2
            -0.008, -0.009, -0.007, // t=3
            0.022, 0.021, 0.023, // t=4
        ];
        let pca = PcaFactorModel::fit(5, 3, &returns, 1)?;
        assert!(pca.eigenvalues[0] > 2.8); // First eigenportfolio explains >93% of variance!
        let resid = pca.extract_residuals(&[0.020, 0.020, 0.020])?;
        assert!(resid.iter().all(|r| r.abs() < 0.005));

        // Cross-sectional sector + beta neutralization
        let neut = neutralize_cross_section(
            &[1.0, 2.0, 10.0, 12.0],
            Some(&[0, 0, 1, 1]),
            Some(&[0.8, 1.2, 0.9, 1.1]),
            3.0,
        )?;
        let mean_neut: f64 = neut.iter().sum::<f64>() / 4.0;
        assert!(mean_neut.abs() < 1e-12);

        // GBDT tree ensemble test
        let tree = GbdtTree {
            nodes: vec![
                GbdtNode {
                    is_leaf: false,
                    feature_index: 0,
                    threshold: 0.0,
                    left_child: 1,
                    right_child: 2,
                    leaf_value: 0.0,
                },
                GbdtNode {
                    is_leaf: true,
                    feature_index: 0,
                    threshold: 0.0,
                    left_child: 0,
                    right_child: 0,
                    leaf_value: -1.5,
                },
                GbdtNode {
                    is_leaf: true,
                    feature_index: 0,
                    threshold: 0.0,
                    left_child: 0,
                    right_child: 0,
                    leaf_value: 2.0,
                },
            ],
        };
        let gbdt = GbdtEnsemble::new(2, 0.0, true, vec![tree])?;
        let mut score = [0.0; 1];
        gbdt.predict(FeatureVector::new(&[0.5, -0.1])?, &mut score)?;
        assert!(score[0] > 0.85);

        // Causal Conv1d + Dense TCN/DeepLOB neural network test
        let tcn = NeuralSequenceModel::new(
            Some(TemporalConv1dSpec {
                seq_len: 3,
                in_channels: 2,
                out_channels: 2,
                kernel_size: 2,
                weights: vec![0.5; 8],
                bias: vec![0.0, 0.0],
                activation: ActivationKind::Relu,
            }),
            vec![DenseLayerSpec {
                in_dim: 2,
                out_dim: 1,
                weights: vec![1.0, -0.5],
                bias: vec![0.1],
                activation: ActivationKind::Tanh,
            }],
        )?;
        let mut nn_out = [0.0; 1];
        tcn.predict(
            FeatureVector::new(&[1.0, 1.0, 2.0, 2.0, 3.0, 3.0])?,
            &mut nn_out,
        )?;
        assert!(nn_out[0] > 0.0 && nn_out[0] <= 1.0);
        Ok(())
    }
}
