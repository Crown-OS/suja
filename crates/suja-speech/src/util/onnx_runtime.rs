//! ONNX Runtime of the system: the `onnxruntime` package (`onnxruntime-cpu` or
//! `onnxruntime-cuda`) installs `/usr/lib/libonnxruntime.so`, which loads once for the
//! whole process. ONNX Runtime allows one environment for each process, so the sessions of
//! suja use the environment of the recognizer (`streaming-asr`).

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use ort::environment::Environment;
use ort::session::Session;
use ort::session::builder::GraphOptimizationLevel;

use crate::error::SpeechError;

const LIBRARY_VARIABLE: &str = "ORT_DYLIB_PATH";
const INSTALLED_LIBRARY: &str = "/usr/lib/libonnxruntime.so";
static LIBRARY: LazyLock<Result<(), String>> = LazyLock::new(load_library);

/// `$ORT_DYLIB_PATH` if set, else the library of the `onnxruntime` package.
fn library_path() -> PathBuf {
    std::env::var_os(LIBRARY_VARIABLE)
        .filter(|path| !path.is_empty())
        .map_or_else(|| PathBuf::from(INSTALLED_LIBRARY), PathBuf::from)
}

/// `ort` panics when the library is missing, so the file is checked first.
fn load_library() -> Result<(), String> {
    let path = library_path();
    if !path.is_file() {
        return Err(format!(
            "ONNX Runtime is not installed: {} is missing (package onnxruntime)",
            path.display()
        ));
    }
    ort::init_from(&path)
        .map(drop)
        .map_err(|error| format!("ONNX Runtime at {}: {error}", path.display()))
}

/// Loads ONNX Runtime if it is not loaded yet.
pub fn environment() -> Result<&'static Environment, SpeechError> {
    LIBRARY
        .as_ref()
        .map_err(|error| SpeechError::Runtime(error.clone()))?;
    Ok(streaming_asr::environment()?)
}

/// A CPU session of the model at `path`.
pub fn open_session(path: &Path, threads: usize) -> Result<Session, SpeechError> {
    if !path.is_file() {
        return Err(SpeechError::MissingModel(path.display().to_string()));
    }
    let session = Session::builder(environment()?)?
        .with_optimization_level(GraphOptimizationLevel::Level3)?
        .with_intra_threads(threads.max(1))?
        .commit_from_file(path)?;
    Ok(session)
}
