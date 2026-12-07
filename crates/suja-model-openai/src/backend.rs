use std::net::IpAddr;
use std::ops::ControlFlow;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use reqwest::{Client, Response, Url};
use suja_model::{
    AudioInput, CancellationToken, ChatModel, Finish, FinishReason, ModelCapabilities, ModelError,
    ModelEvent, ModelStream, TurnRequest, Usage,
};
use suja_model_http::{Credential, CredentialError, HttpCredentials, for_each_event, send_request};
use tokio::sync::mpsc;

use crate::audio::encode_wav;
use crate::options::OpenAiOptions;
use crate::reply::ReplyDecoder;
use crate::request::request_body;

type EventSender = mpsc::UnboundedSender<Result<ModelEvent, ModelError>>;

/// A server with the OpenAI Chat Completions API.
pub struct OpenAiBackend {
    shared: Arc<Shared>,
    capabilities: ModelCapabilities,
    accepts_audio: bool,
}

struct Shared {
    options: OpenAiOptions,
    endpoint: String,
    credentials: HttpCredentials,
    local_client: Option<Client>,
}

impl OpenAiBackend {
    pub fn new(options: OpenAiOptions) -> Result<Self, CredentialError> {
        let local_client = options
            .audio_input
            .then(|| audio_client(&options))
            .transpose()?;
        let credentials = HttpCredentials::new(options.credential.clone())?;
        let accepts_audio = local_client.is_some();
        Ok(Self::with_credentials(
            options,
            credentials,
            local_client,
            accepts_audio,
        ))
    }

    /// A local server on the UNIX socket `socket`, such as llama-server started with
    /// `--host <path>.sock`. The host of `options.base_url` is not used. Audio input needs no
    /// loopback address here, because the socket does not leave the machine.
    pub fn on_unix_socket(options: OpenAiOptions, socket: &Path) -> Result<Self, CredentialError> {
        let credentials = HttpCredentials::on_unix_socket(socket)?;
        let accepts_audio = options.audio_input;
        let mut backend = Self::with_credentials(options, credentials, None, accepts_audio);
        backend.capabilities.runs_locally = true;
        Ok(backend)
    }

    fn with_credentials(
        options: OpenAiOptions,
        credentials: HttpCredentials,
        local_client: Option<Client>,
        accepts_audio: bool,
    ) -> Self {
        let capabilities = ModelCapabilities {
            context_tokens: options.context_tokens,
            parallel_tool_calls: true,
            runs_locally: local_client.is_some() || is_loopback(&options.base_url),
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
                local_client,
            }),
            capabilities,
            accepts_audio,
        }
    }
}

impl ChatModel for OpenAiBackend {
    fn capabilities(&self) -> ModelCapabilities {
        self.capabilities
    }

    fn stream(&self, request: TurnRequest, cancel: CancellationToken) -> ModelStream {
        self.start_stream(request, None, cancel)
    }

    fn accepts_audio(&self) -> bool {
        self.accepts_audio
    }

    fn stream_with_audio(
        &self,
        request: TurnRequest,
        audio: Arc<AudioInput>,
        cancel: CancellationToken,
    ) -> ModelStream {
        self.start_stream(request, self.accepts_audio().then_some(audio), cancel)
    }
}

impl OpenAiBackend {
    fn start_stream(
        &self,
        request: TurnRequest,
        audio: Option<Arc<AudioInput>>,
        cancel: CancellationToken,
    ) -> ModelStream {
        let (events, stream) = mpsc::unbounded_channel();
        let shared = self.shared.clone();
        tokio::spawn(async move {
            let event = shared
                .reply(&request, audio.as_deref(), &cancel, &events)
                .await
                .map(ModelEvent::Finished);
            let _ = events.send(event);
        });
        stream
    }
}

impl Shared {
    async fn request(
        &self,
        request: &TurnRequest,
        audio: Option<&AudioInput>,
        cancel: &CancellationToken,
    ) -> Result<Option<Response>, ModelError> {
        tracing::debug!(
            model = %self.options.model,
            endpoint = %self.endpoint,
            messages = request.transcript.len(),
            tools = request.tools.len(),
            audio_seconds = audio.map(|audio| audio.samples.len() as f32 / audio.sample_rate.max(1) as f32),
            "OpenAI-compatible request"
        );
        let authorized = self.credentials.authorized().await?;
        let client = self.local_client.as_ref().unwrap_or(&authorized.client);
        let mut builder = client.post(&self.endpoint).json(&request_body(
            &self.options,
            request,
            audio.map(encode_wav).transpose()?,
        ));
        if let Some(key) = &authorized.api_key {
            builder = builder.bearer_auth(key);
        }
        send_request(builder, cancel)
            .await
            .map_err(context_full_as_such)
    }

    async fn reply(
        &self,
        request: &TurnRequest,
        audio: Option<&AudioInput>,
        cancel: &CancellationToken,
        events: &EventSender,
    ) -> Result<Finish, ModelError> {
        if cancel.is_cancelled() {
            return Ok(cancelled());
        }
        let response = match self.request(request, audio, cancel).await {
            Err(_) if audio.is_some() && !cancel.is_cancelled() => {
                tracing::warn!("audio request failed, retrying with the transcript");
                self.request(request, None, cancel).await?
            }
            result => result?,
        };
        let Some(response) = response else {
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

fn audio_client(options: &OpenAiOptions) -> Result<Client, CredentialError> {
    let local = Url::parse(&options.base_url).ok().is_some_and(|url| {
        matches!(url.scheme(), "http" | "https")
            && url.query().is_none()
            && url.fragment().is_none()
            && url.host_str().is_some_and(|host| {
                host.trim_matches(['[', ']'])
                    .parse::<IpAddr>()
                    .is_ok_and(|address| address.is_loopback())
            })
    });
    if !local || matches!(options.credential, Credential::Secret { .. }) {
        return Err(CredentialError::Client(
            "audio input requires a loopback address and a direct connection".into(),
        ));
    }
    Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(60))
        .build()
        .map_err(|error| CredentialError::Client(error.to_string()))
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
