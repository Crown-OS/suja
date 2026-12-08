#[derive(Debug, thiserror::Error)]
pub enum RouterError {
    #[error("local model: {0}")]
    Llama(String),
    #[error("crownos-inference: {0}")]
    Inference(String),
    #[error("model {0} not found")]
    MissingModel(String),
    #[error(transparent)]
    Credential(#[from] suja_model_http::CredentialError),
}
