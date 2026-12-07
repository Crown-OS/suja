use std::path::PathBuf;
use std::sync::Arc;

use suja_model::{
    CancellationToken, ChatModel, Entry, ModelCapabilities, ModelStream, ToolSpec, TurnRequest,
};
use suja_model_http::Credential;
use suja_model_openai::{OpenAiBackend, OpenAiOptions, TokenLimitField};

use crate::error::LlmError;
use crate::sampling::SamplingOptions;
use crate::server::LlamaServer;

/// llama-server takes requests on its socket whatever the host of the URL.
const BASE_URL: &str = "http://localhost/v1";

#[derive(Clone, Debug)]
pub struct LlamaBackendOptions {
    pub model_path: PathBuf,
    pub gpu_layers: u32,
    pub context_tokens: u32,
    pub sampling: SamplingOptions,
}

/// A GGUF model on this machine, served by a llama-server that this backend owns. The
/// server renders the chat template of the model, finds its tool calls, and keeps the prompt
/// of the last request in its cache, so a request that extends it reads only the new part.
pub struct LlamaBackend {
    chat: OpenAiBackend,
    capabilities: ModelCapabilities,
    /// Dropped after `chat`: the server stops when the backend drops.
    _server: LlamaServer,
}

impl LlamaBackend {
    pub async fn load(options: LlamaBackendOptions) -> Result<Self, LlmError> {
        let is_file = tokio::fs::metadata(&options.model_path)
            .await
            .is_ok_and(|metadata| metadata.is_file());
        if !is_file {
            return Err(LlmError::MissingModel(
                options.model_path.display().to_string(),
            ));
        }
        let server = LlamaServer::start(&options).await?;
        let model = options
            .model_path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default();
        let chat = OpenAiBackend::on_unix_socket(
            OpenAiOptions {
                base_url: BASE_URL.into(),
                model,
                credential: Credential::None,
                context_tokens: options.context_tokens,
                token_limit: TokenLimitField::MaxTokens,
                audio_input: false,
            },
            server.socket(),
        )
        .map_err(|error| LlmError::Server(error.to_string()))?;
        Ok(Self {
            chat,
            capabilities: ModelCapabilities {
                context_tokens: options.context_tokens,
                parallel_tool_calls: false,
                runs_locally: true,
            },
            _server: server,
        })
    }
}

impl ChatModel for LlamaBackend {
    fn capabilities(&self) -> ModelCapabilities {
        self.capabilities
    }

    fn stream(&self, request: TurnRequest, cancel: CancellationToken) -> ModelStream {
        self.chat.stream(request, cancel)
    }

    /// Sends a request with the system prompt, the tools and an empty user message, so the
    /// prompt cache of the server holds their part of each later request.
    fn warm_up(&self, system: &Arc<str>, tools: &Arc<[ToolSpec]>) {
        let request = TurnRequest {
            system: system.clone(),
            tools: tools.clone(),
            transcript: vec![Entry::User(String::new())],
            max_reply_tokens: 1,
        };
        let mut events = self.chat.stream(request, CancellationToken::new());
        tokio::spawn(async move {
            while let Some(event) = events.recv().await {
                if let Err(error) = event {
                    tracing::warn!(%error, "prompt cache warm-up failed");
                }
            }
        });
    }
}
