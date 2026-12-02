#[derive(Debug, thiserror::Error)]
pub enum SpeechError {
    #[error("model file missing: {0}")]
    MissingModel(String),
    #[error("speech runtime: {0}")]
    Runtime(String),
}

impl<R> From<ort::Error<R>> for SpeechError
where
    ort::Error<R>: std::fmt::Display,
{
    fn from(error: ort::Error<R>) -> Self {
        Self::Runtime(error.to_string())
    }
}

impl From<streaming_asr::AsrError> for SpeechError {
    fn from(error: streaming_asr::AsrError) -> Self {
        Self::Runtime(error.to_string())
    }
}
