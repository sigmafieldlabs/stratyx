//! Pure-Rust `.onnx` computation graph loader and [`ModelInference`] executor powered by
//! `tract-onnx` (`feature = "onnx"` on `stratyx-signals`, `U4`).

use std::io::Cursor;
use std::path::Path;

use stratyx_core::{Error, Result};
use tract_onnx::prelude::*;

use crate::ml::{FeatureVector, ModelInference};

type RunnableOnnxPlan = SimplePlan<TypedFact, Box<dyn TypedOp>, Graph<TypedFact, Box<dyn TypedOp>>>;

/// Pure-Rust ONNX inference runner executing standard PyTorch / LightGBM / scikit-learn `.onnx`
/// models via `tract-onnx` with zero C++ or Python runtime dependencies (`U4`).
#[derive(Debug, Clone)]
pub struct OnnxModel {
    plan: RunnableOnnxPlan,
    input_dim: usize,
    output_dim: usize,
    expects_f64: bool,
}

impl OnnxModel {
    /// Parses, optimizes, and prepares an executable [`OnnxModel`] from in-memory `.onnx` bytes.
    ///
    /// Expects a 2D batch-first input tensor `[1, input_dim]` (`f32` or `f64`).
    ///
    /// # Errors
    ///
    /// Returns [`Error::ProtocolDecode`] or [`Error::Validation`] if ONNX protobuf parsing, shape
    /// inference, or graph optimization fails.
    pub fn from_onnx_bytes(
        onnx_bytes: &[u8],
        input_dim: usize,
        output_dim: usize,
        expects_f64: bool,
    ) -> Result<Self> {
        if input_dim == 0 || output_dim == 0 {
            return Err(Error::invalid(
                "onnx.shape",
                "input_dim and output_dim must both be >= 1",
            ));
        }
        let mut cursor = Cursor::new(onnx_bytes);
        let dt = if expects_f64 {
            f64::datum_type()
        } else {
            f32::datum_type()
        };
        let plan = tract_onnx::onnx()
            .model_for_read(&mut cursor)
            .map_err(|e| Error::ProtocolDecode {
                protocol: "ONNX",
                reason: e.to_string(),
            })?
            .with_input_fact(0, InferenceFact::dt_shape(dt, tvec![1, input_dim]))
            .map_err(|e| Error::ProtocolDecode {
                protocol: "ONNX_SHAPE",
                reason: e.to_string(),
            })?
            .into_optimized()
            .map_err(|e| Error::ProtocolDecode {
                protocol: "ONNX_OPT",
                reason: e.to_string(),
            })?
            .into_runnable()
            .map_err(|e| Error::ProtocolDecode {
                protocol: "ONNX_PLAN",
                reason: e.to_string(),
            })?;

        Ok(Self {
            plan,
            input_dim,
            output_dim,
            expects_f64,
        })
    }

    /// Loads an [`OnnxModel`] directly from a filesystem `.onnx` path.
    ///
    /// # Errors
    ///
    /// Returns [`Error::ProtocolDecode`] if reading or parsing fails.
    pub fn from_onnx_file(
        path: &Path,
        input_dim: usize,
        output_dim: usize,
        expects_f64: bool,
    ) -> Result<Self> {
        let bytes = std::fs::read(path).map_err(|e| Error::ProtocolDecode {
            protocol: "ONNX_FILE",
            reason: e.to_string(),
        })?;
        Self::from_onnx_bytes(&bytes, input_dim, output_dim, expects_f64)
    }

    /// Output score dimensionality.
    #[must_use]
    pub const fn output_dim(&self) -> usize {
        self.output_dim
    }
}

impl ModelInference for OnnxModel {
    fn input_dim(&self) -> usize {
        self.input_dim
    }

    fn predict(&self, features: FeatureVector<'_>, out_scores: &mut [f64]) -> Result<()> {
        let slice = features.as_slice();
        if slice.len() != self.input_dim || out_scores.len() < self.output_dim {
            return Err(Error::invalid(
                "onnx.predict",
                "feature length must equal input_dim and out_scores must fit output_dim",
            ));
        }

        let input_tensor: Tensor = if self.expects_f64 {
            tract_ndarray::Array2::from_shape_vec((1, self.input_dim), slice.to_vec())
                .map_err(|e| Error::invalid("onnx.tensor", e.to_string()))?
                .into()
        } else {
            let f32_vec: Vec<f32> = slice.iter().map(|&v| v as f32).collect();
            tract_ndarray::Array2::from_shape_vec((1, self.input_dim), f32_vec)
                .map_err(|e| Error::invalid("onnx.tensor", e.to_string()))?
                .into()
        };

        let outputs =
            self.plan
                .run(tvec!(input_tensor.into()))
                .map_err(|e| Error::ProtocolDecode {
                    protocol: "ONNX_RUN",
                    reason: e.to_string(),
                })?;
        let first = outputs.first().ok_or_else(|| Error::ProtocolDecode {
            protocol: "ONNX_RUN",
            reason: String::from("ONNX graph returned zero output tensors"),
        })?;
        let cast_f64 = first.cast_to::<f64>().map_err(|e| Error::ProtocolDecode {
            protocol: "ONNX_CAST",
            reason: e.to_string(),
        })?;
        let flat = cast_f64
            .as_slice::<f64>()
            .map_err(|e| Error::ProtocolDecode {
                protocol: "ONNX_SLICE",
                reason: e.to_string(),
            })?;
        if flat.len() < self.output_dim {
            return Err(Error::ProtocolDecode {
                protocol: "ONNX_OUTPUT",
                reason: String::from("ONNX output tensor smaller than expected output_dim"),
            });
        }
        out_scores[..self.output_dim].copy_from_slice(&flat[..self.output_dim]);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use stratyx_core::Result;

    use crate::ml::{FeatureVector, ModelInference};
    use crate::onnx::OnnxModel;

    fn pb_tag(field: u32, wire: u32) -> u8 {
        ((field << 3) | wire) as u8
    }

    fn push_varint(out: &mut Vec<u8>, mut val: usize) {
        loop {
            let mut byte = (val & 0x7F) as u8;
            val >>= 7;
            if val != 0 {
                byte |= 0x80;
            }
            out.push(byte);
            if val == 0 {
                break;
            }
        }
    }

    fn push_bytes_field(out: &mut Vec<u8>, field: u32, payload: &[u8]) {
        out.push(pb_tag(field, 2));
        push_varint(out, payload.len());
        out.extend_from_slice(payload);
    }

    fn push_varint_field(out: &mut Vec<u8>, field: u32, val: usize) {
        out.push(pb_tag(field, 0));
        push_varint(out, val);
    }

    fn encode_value_info_f32(name: &str, d0: usize, d1: usize) -> Vec<u8> {
        let mut dim0 = Vec::new();
        push_varint_field(&mut dim0, 1, d0);
        let mut dim1 = Vec::new();
        push_varint_field(&mut dim1, 1, d1);
        let mut shape = Vec::new();
        push_bytes_field(&mut shape, 1, &dim0);
        push_bytes_field(&mut shape, 1, &dim1);

        let mut tensor_type = Vec::new();
        push_varint_field(&mut tensor_type, 1, 1); // TensorProto::FLOAT = 1
        push_bytes_field(&mut tensor_type, 2, &shape);

        let mut type_proto = Vec::new();
        push_bytes_field(&mut type_proto, 1, &tensor_type);

        let mut vi = Vec::new();
        push_bytes_field(&mut vi, 1, name.as_bytes());
        push_bytes_field(&mut vi, 2, &type_proto);
        vi
    }

    /// Synthesizes a valid minimal ONNX v7 (opset 13) protobuf graph computing `Y = Tanh(MatMul(X, W))`
    /// with `X: [1, 3]`, `W: [3, 1] = [[0.5], [-0.25], [1.0]]` -> `Y: [1, 1]`.
    fn build_minimal_onnx_linear_tanh_bytes() -> Vec<u8> {
        // Initializer W: TensorProto { dims=[3, 1], data_type=FLOAT(1), float_data=[0.5, -0.25, 1.0], name="W" }
        let mut w_tensor = Vec::new();
        push_varint_field(&mut w_tensor, 1, 3);
        push_varint_field(&mut w_tensor, 1, 1);
        push_varint_field(&mut w_tensor, 2, 1); // FLOAT
        let mut raw_floats = Vec::with_capacity(12);
        for val in [0.5_f32, -0.25_f32, 1.0_f32] {
            raw_floats.extend_from_slice(&val.to_le_bytes());
        }
        push_bytes_field(&mut w_tensor, 4, &raw_floats); // packed float_data
        push_bytes_field(&mut w_tensor, 8, b"W");

        // Node 1: MatMul(X, W) -> Z
        let mut node_mm = Vec::new();
        push_bytes_field(&mut node_mm, 1, b"X");
        push_bytes_field(&mut node_mm, 1, b"W");
        push_bytes_field(&mut node_mm, 2, b"Z");
        push_bytes_field(&mut node_mm, 4, b"MatMul");

        // Node 2: Tanh(Z) -> Y
        let mut node_th = Vec::new();
        push_bytes_field(&mut node_th, 1, b"Z");
        push_bytes_field(&mut node_th, 2, b"Y");
        push_bytes_field(&mut node_th, 4, b"Tanh");

        // GraphProto
        let mut graph = Vec::new();
        push_bytes_field(&mut graph, 1, &node_mm);
        push_bytes_field(&mut graph, 1, &node_th);
        push_bytes_field(&mut graph, 2, b"stratyx_alpha");
        push_bytes_field(&mut graph, 5, &w_tensor);
        push_bytes_field(&mut graph, 11, &encode_value_info_f32("X", 1, 3));
        push_bytes_field(&mut graph, 12, &encode_value_info_f32("Y", 1, 1));

        // OperatorSetIdProto (version = 13)
        let mut opset = Vec::new();
        push_varint_field(&mut opset, 2, 13);

        // ModelProto (ir_version = 7)
        let mut model = Vec::new();
        push_varint_field(&mut model, 1, 7);
        push_bytes_field(&mut model, 7, &graph);
        push_bytes_field(&mut model, 8, &opset);
        model
    }

    #[test]
    fn onnx_model_loads_and_executes_pure_rust_inference() -> Result<()> {
        let onnx_bytes = build_minimal_onnx_linear_tanh_bytes();
        let model = OnnxModel::from_onnx_bytes(&onnx_bytes, 3, 1, false)?;
        let mut out = [0.0_f64; 1];
        // X = [2.0, 4.0, 0.5] -> dot(X, W) = 2*0.5 + 4*(-0.25) + 0.5*1.0 = 0.5 -> tanh(0.5) ≈ 0.462117
        model.predict(FeatureVector::new(&[2.0, 4.0, 0.5])?, &mut out)?;
        assert!((out[0] - libm::tanh(0.5)).abs() < 1e-5);
        Ok(())
    }
}
