use std::ops::ControlFlow;
use std::path::Path;
use std::sync::Arc;

use suja_model::{
    CancellationToken, ChatModel, Finish, FinishReason, ModelCapabilities, ModelError, ModelEvent,
    ModelStream, TurnRequest, Usage,
};
use suja_model_http::{CredentialError, HttpCredentials, for_each_event, send_request};
use tokio::sync::mpsc;

use crate::options::OpenAiOptions;
use crate::reply::ReplyDecoder;
use crate::request::request_body;

type EventSender = mpsc::UnboundedSender<Result<ModelEvent, ModelError>>;

/// A server with the OpenAI Chat Completions API.
pub struct OpenAiBackend {
    shared: Arc<Shared>,
    capabilities: ModelCapabilities,
}

struct Shared {
    options: OpenAiOptions,
    endpoint: String,
    credentials: HttpCredentials,
}

impl OpenAiBackend {
    pub fn new(options: OpenAiOptions) -> Result<Self, CredentialError> {
        let credentials = HttpCredentials::new(options.credential.clone())?;
        Ok(Self::with_credentials(options, credentials))
    }

    /// A local server on the UNIX socket `socket`, such as llama-server started with
    /// `--host <path>.sock`. The host of `options.base_url` is not used.
    pub fn on_unix_socket(options: OpenAiOptions, socket: &Path) -> Result<Self, CredentialError> {
        let credentials = HttpCredentials::on_unix_socket(socket)?;
        let mut backend = Self::with_credentials(options, credentials);
        backend.capabilities.runs_locally = true;
        Ok(backend)
    }

    fn with_credentials(options: OpenAiOptions, credentials: HttpCredentials) -> Self {
        let capabilities = ModelCapabilities {
            context_tokens: options.context_tokens,
            parallel_tool_calls: true,
            runs_locally: is_loopback(&options.base_url),
        };
        let endpoint = format!(
            "{}/chat/completions",
            options.base_url.trim_end_matches('/')
        );
        Self {
            shared: Arc::new(Shared {
                options,
                endpoint,
                credentials,
            }),
            capabilities,
        }
    }
}

impl ChatModel for OpenAiBackend {
    fn capabilities(&self) -> ModelCapabilities {
        self.capabilities
    }

    fn stream(&self, request: TurnRequest, cancel: CancellationToken) -> ModelStream {
        let (events, stream) = mpsc::unbounded_channel();
        let shared = self.shared.clone();
        tokio::spawn(async move {
            let event = shared
                .reply(&request, &cancel, &events)
                .await
                .map(ModelEvent::Finished);
            let _ = events.send(event);
        });
        stream
    }
}

impl Shared {
    async fn reply(
        &self,
        request: &TurnRequest,
        cancel: &CancellationToken,
        events: &EventSender,
    ) -> Result<Finish, ModelError> {
        let authorized = self.credentials.authorized().await?;
        let mut builder = authorized
            .client
            .post(&self.endpoint)
            .json(&request_body(&self.options, request));
        if let Some(key) = &authorized.api_key {
            builder = builder.bearer_auth(key);
        }
        let Some(response) = send_request(builder, cancel)
            .await
            .map_err(context_full_as_such)?
        else {
            return Ok(cancelled());
        };
        let mut decoder = ReplyDecoder::default();
        for_each_event(response, cancel, |event| {
            if event.data == "[DONE]" {
                return Ok(ControlFlow::Break(()));
            }
            if let Some(text) = decoder.decode(&event.data)? {
                let _ = events.send(Ok(ModelEvent::Text(text)));
            }
            Ok(ControlFlow::Continue(()))
        })
        .await?;
        if cancel.is_cancelled() {
            return Ok(cancelled());
        }
        let (calls, reason, usage) = decoder.finish()?;
        for call in calls {
            let _ = events.send(Ok(ModelEvent::ToolCall(call)));
        }
        Ok(Finish {
            reason,
            usage,
            backend_data: None,
        })
    }
}

/// The error codes of a request that does not fit in the context: llama-server and OpenAI.
const CONTEXT_FULL_CODES: [&str; 2] = ["exceed_context_size_error", "context_length_exceeded"];

/// A refused request that does not fit in the context becomes [`ModelError::ContextFull`], so
/// the agent can make the conversation shorter.
fn context_full_as_such(error: ModelError) -> ModelError {
    match error {
        ModelError::Request(message)
            if CONTEXT_FULL_CODES.iter().any(|code| message.contains(code)) =>
        {
            ModelError::ContextFull
        }
        other => other,
    }
}

fn cancelled() -> Finish {
    Finish {
        reason: FinishReason::Cancelled,
        usage: Usage::default(),
        backend_data: None,
    }
}

fn is_loopback(base_url: &str) -> bool {
    reqwest::Url::parse(base_url)
        .ok()
        .and_then(|url| url.host_str().map(str::to_owned))
        .is_some_and(|host| matches!(host.as_str(), "localhost" | "127.0.0.1" | "[::1]"))
}
