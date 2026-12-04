use std::path::{Path, PathBuf};

use ort::environment::Environment;
use ort::session::Session;
use ort::session::builder::GraphOptimizationLevel;

use super::error::{DiarizeError, DiarizeResult, sanitize_message};

/// Open an ONNX model with CPU-only execution and a bounded thread count.
pub(crate) fn open_session(
    environment: &Environment,
    path: &Path,
    threads: usize,
) -> DiarizeResult<Session> {
    let result = (|| {
        let mut builder = Session::builder(environment)?
            .with_intra_threads(threads)?
            .with_inter_threads(1)?
            .with_optimization_level(GraphOptimizationLevel::Level3)?;
        builder.commit_from_file(path)
    })();

    result.map_err(|error| {
        DiarizeError::ModelLoad(sanitize_message(error.to_string(), [PathBuf::from(path)]))
    })
}

/// Build a process-global ONNX Runtime environment.
///
/// Telemetry is disabled explicitly: Microsoft-provided ONNX Runtime builds
/// enable it by default, and the product must not send anything.
pub(crate) fn environment() -> DiarizeResult<Environment> {
    ort::init()
        .with_name("meetingmemory")
        .with_telemetry(false)
        .build()
        .map_err(|error| {
            let dylib = std::env::var("ORT_DYLIB_PATH").ok().map(PathBuf::from);
            DiarizeError::OrtInit(sanitize_message(error.to_string(), dylib))
        })
}
