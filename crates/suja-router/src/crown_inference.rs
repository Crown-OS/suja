//! Models that crownos-inferenced serves. The daemon plans each model for this machine and
//! starts it on the first request, so Suja only names the model.

use std::path::PathBuf;
use std::sync::Arc;

use serde::Deserialize;
use suja_model::ChatModel;
use suja_model_http::Credential;
use suja_model_openai::{OpenAiBackend, OpenAiOptions, TokenLimitField};

use crate::error::RouterError;

/// The daemon takes requests on its socket whatever the host of the URL.
const BASE_URL: &str = "http://localhost/v1";
const MODELS_URL: &str = "http://localhost/v1/models";
/// Under the runtime directory of the user.
const SOCKET: &str = "crownos-inference/api.sock";
const DEFAULT_CONTEXT_TOKENS: u32 = 8192;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct CrownInferenceOptions {
    /// A model id from `crown-infer list`. Not set, the first installed model.
    pub model: Option<String>,
    pub context_tokens: u32,
}

impl Default for CrownInferenceOptions {
    fn default() -> Self {
        Self {
            model: None,
            context_tokens: DEFAULT_CONTEXT_TOKENS,
        }
    }
}

#[derive(Deserialize)]
struct ModelList {
    enabled: bool,
    data: Vec<ListedModel>,
}

#[derive(Deserialize)]
struct ListedModel {
    id: String,
    #[serde(default)]
    audio: bool,
}

pub(crate) async fn load(
    options: &CrownInferenceOptions,
) -> Result<Arc<dyn ChatModel>, RouterError> {
    let socket = socket_path()?;
    let unavailable = |error: reqwest::Error| RouterError::Inference(error.to_string());
    let list: ModelList = reqwest::Client::builder()
        .unix_socket(socket.as_path())
        .build()
        .map_err(unavailable)?
        .get(MODELS_URL)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(unavailable)?
        .json()
        .await
        .map_err(unavailable)?;
    if !list.enabled {
        return Err(RouterError::Inference(
            "local AI models are turned off in Settings".into(),
        ));
    }
    let model = choose(&list.data, options.model.as_deref())?;
    let backend = OpenAiBackend::on_unix_socket(
        OpenAiOptions {
            base_url: BASE_URL.into(),
            model: model.id.clone(),
            credential: Credential::None,
            context_tokens: options.context_tokens,
            token_limit: TokenLimitField::MaxTokens,
            audio_input: model.audio,
        },
        &socket,
    )?;
    Ok(Arc::new(backend))
}

fn choose<'a>(
    models: &'a [ListedModel],
    wanted: Option<&str>,
) -> Result<&'a ListedModel, RouterError> {
    match wanted {
        Some(id) => models.iter().find(|model| model.id == id),
        None => models.first(),
    }
    .ok_or_else(|| RouterError::MissingModel(wanted.unwrap_or("any local model").to_owned()))
}

fn socket_path() -> Result<PathBuf, RouterError> {
    dirs::runtime_dir()
        .map(|runtime| runtime.join(SOCKET))
        .ok_or_else(|| RouterError::Inference("XDG_RUNTIME_DIR is not set".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listed(id: &str) -> ListedModel {
        ListedModel {
            id: id.into(),
            audio: false,
        }
    }

    #[test]
    fn a_named_model_must_be_installed_and_no_name_takes_the_first() {
        let models = [listed("gemma"), listed("qwen")];
        assert!(matches!(choose(&models, Some("qwen")), Ok(model) if model.id == "qwen"));
        assert!(matches!(choose(&models, None), Ok(model) if model.id == "gemma"));
        assert!(matches!(
            choose(&models, Some("llama")),
            Err(RouterError::MissingModel(_))
        ));
    }
}
