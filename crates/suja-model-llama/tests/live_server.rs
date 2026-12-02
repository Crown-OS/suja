//! Runs the backend on a real llama-server. Needs `llama-server` on the PATH and a GGUF chat
//! model with tool calls in its template, such as Qwen2.5-0.5B-Instruct:
//!
//! ```sh
//! SUJA_LIVE_MODEL=/path/to/model.gguf cargo test -p suja-model-llama --test live_server -- --ignored
//! ```
#![allow(clippy::expect_used)]

use std::sync::Arc;

use serde_json::json;
use suja_model::{CancellationToken, ChatModel, Entry, ModelEvent, ToolSpec, TurnRequest};
use suja_model_llama::{LlamaBackend, LlamaBackendOptions, SamplingOptions};

async fn backend() -> LlamaBackend {
    let model_path = std::env::var_os("SUJA_LIVE_MODEL")
        .expect("set SUJA_LIVE_MODEL to a GGUF model")
        .into();
    LlamaBackend::load(LlamaBackendOptions {
        model_path,
        gpu_layers: 0,
        context_tokens: 4096,
        sampling: SamplingOptions::default(),
    })
    .await
    .expect("llama-server starts")
}

async fn events(model: &LlamaBackend, request: TurnRequest) -> Vec<ModelEvent> {
    let mut stream = model.stream(request, CancellationToken::new());
    let mut events = Vec::new();
    while let Some(event) = stream.recv().await {
        events.push(event.expect("the reply streams"));
    }
    events
}

#[tokio::test]
#[ignore = "needs llama-server and SUJA_LIVE_MODEL"]
async fn the_reply_streams_in_parts_and_a_tool_call_comes_out() {
    let model = backend().await;
    let system: Arc<str> = Arc::from("You are a voice assistant. Answer in one short sentence.");
    let tools: Arc<[ToolSpec]> = Arc::from(vec![ToolSpec {
        name: "set_timer".into(),
        description: "Start a countdown timer".into(),
        parameters: json!({
            "type": "object",
            "properties": {"seconds": {"type": "integer"}},
            "required": ["seconds"],
        }),
    }]);
    model.warm_up(&system, &tools);

    let chat = events(
        &model,
        TurnRequest {
            system: system.clone(),
            tools: Arc::from(Vec::new()),
            transcript: vec![Entry::User("Say hello to Ada.".into())],
            max_reply_tokens: 48,
        },
    )
    .await;
    let parts: Vec<&str> = chat
        .iter()
        .filter_map(|event| match event {
            ModelEvent::Text(text) => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert!(parts.len() > 1, "the text came in one part: {parts:?}");
    assert!(matches!(chat.last(), Some(ModelEvent::Finished(_))));

    let timer = events(
        &model,
        TurnRequest {
            system,
            tools,
            transcript: vec![Entry::User("Set a timer for 60 seconds.".into())],
            max_reply_tokens: 96,
        },
    )
    .await;
    let call = timer.iter().find_map(|event| match event {
        ModelEvent::ToolCall(call) => Some(call),
        _ => None,
    });
    let call = call.expect("a tool call");
    assert_eq!(call.name, "set_timer");
    assert_eq!(call.arguments["seconds"], json!(60));
}

#[tokio::test]
#[ignore = "needs llama-server and SUJA_LIVE_MODEL"]
async fn a_base_and_an_expert_answer_at_the_same_time() {
    let base = backend().await;
    let expert = backend().await;
    let request = || TurnRequest {
        system: Arc::from("Answer in one word."),
        tools: Arc::from(Vec::new()),
        transcript: vec![Entry::User("Say yes.".into())],
        max_reply_tokens: 8,
    };
    for model in [&base, &expert] {
        assert!(matches!(
            events(model, request()).await.last(),
            Some(ModelEvent::Finished(_))
        ));
    }
    drop(expert);
    assert!(matches!(
        events(&base, request()).await.last(),
        Some(ModelEvent::Finished(_))
    ));
}
