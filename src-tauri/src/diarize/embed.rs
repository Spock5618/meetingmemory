use std::path::Path;
use std::sync::Mutex;

use ort::environment::Environment;
use ort::session::Session;
use ort::value::{Tensor, ValueType};

use super::error::{DiarizeError, DiarizeResult};
use super::fbank::{FbankFeatures, NUM_MEL_BINS, compute_fbank};
use super::onnx::open_session;

/// Produces one L2-normalized speaker embedding per audio crop.
pub trait Embedder {
    fn embed(&mut self, samples: &[f32]) -> DiarizeResult<Vec<f32>>;
    fn dim(&self) -> usize;
}

/// WeSpeaker ResNet34-LM ONNX embedder with a kaldi-fbank front-end.
pub struct OnnxEmbedder {
    session: Mutex<Session>,
    dim: usize,
}

impl OnnxEmbedder {
    pub fn new(environment: &Environment, model: &Path, threads: usize) -> DiarizeResult<Self> {
        let session = open_session(environment, model, threads)?;
        if session.inputs().len() != 1 || session.outputs().len() != 1 {
            return Err(DiarizeError::ModelMismatch(
                "the embedding model must have exactly one input and one output".to_string(),
            ));
        }

        let dim = match session.outputs()[0].dtype() {
            ValueType::Tensor { shape, .. } if shape.len() == 2 && shape[1] > 0 => {
                shape[1] as usize
            }
            _ => {
                return Err(DiarizeError::ModelMismatch(
                    "the embedding model must return a 2-D tensor with a static dimension"
                        .to_string(),
                ));
            }
        };

        Ok(Self {
            session: Mutex::new(session),
            dim,
        })
    }

    fn forward(&self, features: &FbankFeatures) -> DiarizeResult<Vec<f32>> {
        let input = Tensor::from_array((
            [1_usize, features.n_frames, NUM_MEL_BINS],
            features.values.clone().into_boxed_slice(),
        ))
        .map_err(|error| DiarizeError::Inference(error.to_string()))?;

        let mut session = self
            .session
            .lock()
            .map_err(|_| DiarizeError::LockPoisoned)?;
        let outputs = session
            .run(ort::inputs![input])
            .map_err(|error| DiarizeError::Inference(error.to_string()))?;
        let (_shape, data) = outputs[0]
            .try_extract_tensor::<f32>()
            .map_err(|error| DiarizeError::ModelMismatch(error.to_string()))?;

        if data.len() != self.dim {
            return Err(DiarizeError::ModelMismatch(format!(
                "the embedding model returned {} values, expected {}",
                data.len(),
                self.dim
            )));
        }

        let mut embedding = data.to_vec();
        let norm = embedding
            .iter()
            .map(|value| f64::from(*value) * f64::from(*value))
            .sum::<f64>()
            .sqrt();
        if !norm.is_finite() || norm < 1e-9 {
            return Err(DiarizeError::ModelMismatch(
                "the embedding model returned a zero vector".to_string(),
            ));
        }
        let norm = norm as f32;
        for value in &mut embedding {
            *value /= norm;
        }
        Ok(embedding)
    }
}

impl Embedder for OnnxEmbedder {
    fn embed(&mut self, samples: &[f32]) -> DiarizeResult<Vec<f32>> {
        let features = compute_fbank(samples)?;
        self.forward(&features)
    }

    fn dim(&self) -> usize {
        self.dim
    }
}
