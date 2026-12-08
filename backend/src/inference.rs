use crate::error::ApiError;
use ort::environment::Environment;
use ort::session::Session;
use ort::value::Tensor;
use std::path::Path;
use std::sync::Mutex;

pub const ISNET_INPUT_SIZE: u32 = 1024;

pub trait BackgroundRemover: Send + Sync {
    fn predict_mask(&self, input_nchw: Vec<f32>, size: u32) -> Result<Vec<f32>, ApiError>;
}

/// CPU-only ONNX Runtime session pool.
///
/// Each concurrent slot checks out its own `Session` so `Session::run(&mut self, ...)`
/// executes in parallel without holding a mutex across inference.
pub struct OnnxRemover {
    _env: Environment,
    sessions: Mutex<Vec<Session>>,
}

struct SessionGuard<'a> {
    pool: &'a Mutex<Vec<Session>>,
    session: Option<Session>,
}

impl<'a> Drop for SessionGuard<'a> {
    fn drop(&mut self) {
        if let Some(session) = self.session.take() {
            if let Ok(mut guard) = self.pool.lock() {
                guard.push(session);
            }
        }
    }
}

impl OnnxRemover {
    pub fn load(
        model_path: &Path,
        pool_size: usize,
        intra_threads: usize,
        inter_threads: usize,
    ) -> Result<Self, ApiError> {
        if !model_path.exists() {
            return Err(ApiError::InferenceFailed(format!(
                "ONNX model not found at '{}'. Run scripts/download-model.sh first.",
                model_path.display()
            )));
        }

        let env = ort::init()
            .with_name("removebgr-api")
            .build()
            .map_err(|e| ApiError::InferenceFailed(format!("ort init failed: {e}")))?;

        let count = pool_size.max(1);
        let mut sessions = Vec::with_capacity(count);
        for _ in 0..count {
            let session = Session::builder(&env)
                .map_err(|e| ApiError::InferenceFailed(format!("session builder failed: {e}")))?
                .with_intra_threads(intra_threads)
                .map_err(|e| ApiError::InferenceFailed(format!("intra_threads failed: {e}")))?
                .with_inter_threads(inter_threads)
                .map_err(|e| ApiError::InferenceFailed(format!("inter_threads failed: {e}")))?
                .commit_from_file(model_path)
                .map_err(|e| {
                    ApiError::InferenceFailed(format!(
                        "failed to load ONNX model '{}': {e}",
                        model_path.display()
                    ))
                })?;
            sessions.push(session);
        }

        Ok(Self {
            _env: env,
            sessions: Mutex::new(sessions),
        })
    }

    fn checkout(&self) -> Result<SessionGuard<'_>, ApiError> {
        let session = self
            .sessions
            .lock()
            .map_err(|_| ApiError::InferenceFailed("session pool mutex poisoned".to_string()))?
            .pop()
            .ok_or_else(|| {
                ApiError::InferenceFailed("no ONNX session available in pool".to_string())
            })?;

        Ok(SessionGuard {
            pool: &self.sessions,
            session: Some(session),
        })
    }
}

impl BackgroundRemover for OnnxRemover {
    fn predict_mask(&self, input_nchw: Vec<f32>, size: u32) -> Result<Vec<f32>, ApiError> {
        let mut guard = self.checkout()?;
        let session = guard
            .session
            .as_mut()
            .ok_or_else(|| ApiError::InferenceFailed("missing checked-out session".to_string()))?;

        let s = size as usize;
        let shape = [1_usize, 3, s, s];
        let input_tensor =
            Tensor::from_array((shape, input_nchw.into_boxed_slice())).map_err(|e| {
                ApiError::InferenceFailed(format!("failed to create input tensor: {e}"))
            })?;

        let outputs = session
            .run(ort::inputs![input_tensor])
            .map_err(|e| ApiError::InferenceFailed(format!("ONNX inference failed: {e}")))?;

        let (_, data) = outputs[0].try_extract_tensor::<f32>().map_err(|e| {
            ApiError::InferenceFailed(format!("failed to extract output tensor: {e}"))
        })?;

        let expected = s * s;
        if data.len() < expected {
            return Err(ApiError::InferenceFailed(format!(
                "output tensor too small: got {}, expected at least {}",
                data.len(),
                expected
            )));
        }

        Ok(data[..expected].to_vec())
    }
}
