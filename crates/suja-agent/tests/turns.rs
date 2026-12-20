use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::json;
use suja_agent::{Agent, HANDOFF_TOOL, TurnEvent};
use suja_model::{
    AudioInput, CancellationToken, ChatModel, Entry, Expert, Finish, FinishReason,
    ModelCapabilities, ModelError, ModelEvent, ModelStream, ToolCall, TurnRequest, Usage,
};
use suja_tools::{Registry, Tool, ToolError, ToolOutcome, ToolSpec};
use tokio::sync::mpsc;

/// Answers each request with the next scripted reply and keeps the requests.
#[derive(Default)]
struct ScriptedModel {
    replies: Mutex<VecDeque<Vec<Result<ModelEvent, ModelError>>>>,
    requests: Mutex<Vec<TurnRequest>>,
    audio_requests: AtomicUsize,
}

impl ScriptedModel {
    fn with_replies(replies: Vec<Vec<ModelEvent>>) -> Arc<Self> {
        Self::with_results(
            replies
                .into_iter()
                .map(|reply| reply.into_iter().map(Ok).collect())
                .collect(),
        )
    }

    fn with_results(replies: Vec<Vec<Result<ModelEvent, ModelError>>>) -> Arc<Self> {
        Arc::new(Self {
            replies: Mutex::new(replies.into()),
            requests: Mutex::default(),
            audio_requests: AtomicUsize::new(0),
        })
    }

    fn requests(&self) -> Vec<TurnRequest> {
        self.requests.lock().map(|r| r.clone()).unwrap_or_default()
    }
}

impl ChatModel for ScriptedModel {
    fn capabilities(&self) -> ModelCapabilities {
        ModelCapabilities {
            context_tokens: 100_000,
            parallel_tool_calls: true,
            runs_locally: true,
        }
    }

    fn stream(&self, request: TurnRequest, _: CancellationToken) -> ModelStream {
        if let Ok(mut requests) = self.requests.lock() {
            requests.push(request);
        }
        let reply = self
            .replies
            .lock()
            .ok()
            .and_then(|mut replies| replies.pop_front())
            .unwrap_or_default();
        let (events, stream) = mpsc::unbounded_channel();
        for event in reply {
            let _ = events.send(event);
        }
        stream
    }

    fn accepts_audio(&self) -> bool {
        true
    }

    fn stream_with_audio(
        &self,
        request: TurnRequest,
        _audio: Arc<AudioInput>,
        cancel: CancellationToken,
    ) -> ModelStream {
        self.audio_requests.fetch_add(1, Ordering::Relaxed);
        self.stream(request, cancel)
    }
}

fn finished(reason: FinishReason) -> ModelEvent {
    ModelEvent::Finished(Finish {
        reason,
        usage: Usage::default(),
        backend_data: None,
    })
}

fn agent(base: &Arc<ScriptedModel>, expert: &Arc<ScriptedModel>) -> Agent {
    let experts = vec![Expert {
        name: "claude".into(),
        use_for: "hard reasoning".into(),
        model: expert.clone(),
    }];
    Agent::new(base.clone(), experts, Arc::new(Registry::default()))
}

async fn turn(agent: &Agent, text: &str) -> Vec<TurnEvent> {
    let mut events = Vec::new();
    let result = agent
        .turn(text, None, CancellationToken::new(), |event| {
            events.push(event)
        })
        .await;
    assert!(result.is_ok(), "{result:?}");
    events
}

fn has_handoff_tool(request: &TurnRequest) -> bool {
    request.tools.iter().any(|tool| tool.name == HANDOFF_TOOL)
}

#[tokio::test]
async fn the_base_hands_off_without_audio_and_keeps_the_experts_answer()
-> Result<(), suja_agent::AgentError> {
    let handoff = ToolCall {
        id: "call_1".into(),
        name: HANDOFF_TOOL.into(),
        arguments: json!({"expert": "claude", "task": "plan three days in Kyoto"}),
    };
    let base = ScriptedModel::with_replies(vec![
        vec![
            ModelEvent::ToolCall(handoff),
            finished(FinishReason::ToolCall),
        ],
        vec![
            ModelEvent::Text("Five days.".into()),
            finished(FinishReason::EndOfTurn),
        ],
    ]);
    let expert = ScriptedModel::with_replies(vec![vec![
        ModelEvent::Text("Start at Fushimi Inari.".into()),
        finished(FinishReason::EndOfTurn),
    ]]);
    let agent = agent(&base, &expert);

    let mut events = Vec::new();
    agent
        .turn_with_audio(
            "plan a trip to Kyoto",
            Some("Travel notes"),
            Some(AudioInput {
                samples: vec![0.5],
                sample_rate: 16_000,
            }),
            CancellationToken::new(),
            |event| events.push(event),
        )
        .await?;
    assert_eq!(base.audio_requests.load(Ordering::Relaxed), 1);
    assert_eq!(expert.audio_requests.load(Ordering::Relaxed), 0);
    assert!(matches!(
        base.requests()[0].transcript.last(),
        Some(Entry::User(text)) if text.contains("[screen: Travel notes]") && text.ends_with("plan a trip to Kyoto")
    ));
    assert!(events.contains(&TurnEvent::Handoff {
        expert: "claude".into(),
        task: "plan three days in Kyoto".into()
    }));
    assert!(events.contains(&TurnEvent::Text("Start at Fushimi Inari.".into())));
    assert_eq!(
        events.last(),
        Some(&TurnEvent::Finished(FinishReason::EndOfTurn))
    );

    let expert_request = &expert.requests()[0];
    assert!(!has_handoff_tool(expert_request));
    assert!(matches!(
        expert_request.transcript.last(),
        Some(Entry::User(text)) if text.contains("plan three days in Kyoto")
    ));

    turn(&agent, "how long should I stay").await;
    assert_eq!(base.audio_requests.load(Ordering::Relaxed), 1);
    let follow_up = &base.requests()[1];
    assert!(has_handoff_tool(follow_up));
    assert!(follow_up.transcript.iter().any(|entry| matches!(
        entry,
        Entry::ToolResults(results) if results[0].call_id == "call_1" && results[0].content == "Start at Fushimi Inari."
    )));
    Ok(())
}

#[tokio::test]
async fn ask_claude_goes_straight_to_the_expert() {
    let base = ScriptedModel::with_replies(Vec::new());
    let expert = ScriptedModel::with_replies(vec![vec![
        ModelEvent::Text("Because of Rayleigh scattering.".into()),
        finished(FinishReason::EndOfTurn),
    ]]);
    let agent = agent(&base, &expert);

    let events = turn(&agent, "ask Claude why is the sky blue").await;
    assert!(base.requests().is_empty());
    assert!(events.contains(&TurnEvent::Handoff {
        expert: "claude".into(),
        task: "why is the sky blue".into()
    }));
    assert!(events.contains(&TurnEvent::Text("Because of Rayleigh scattering.".into())));
}

#[tokio::test]
async fn a_full_context_keeps_only_the_current_turn_and_tries_again() {
    let base = ScriptedModel::with_results(vec![
        vec![
            Ok(ModelEvent::Text("Hello.".into())),
            Ok(finished(FinishReason::EndOfTurn)),
        ],
        vec![Err(ModelError::ContextFull)],
        vec![
            Ok(ModelEvent::Text("Noon.".into())),
            Ok(finished(FinishReason::EndOfTurn)),
        ],
    ]);
    let agent = Agent::new(base.clone(), Vec::new(), Arc::new(Registry::default()));
    turn(&agent, "hi").await;
    let events = turn(&agent, "what time is it").await;
    assert!(events.contains(&TurnEvent::Text("Noon.".into())));
    let retry = &base.requests()[2];
    assert_eq!(retry.transcript.len(), 1);
    assert!(matches!(&retry.transcript[0], Entry::User(text) if text.ends_with("what time is it")));
}

/// Asks before it runs, and after the first yes asks a second question.
struct TwoQuestions {
    yes_count: AtomicUsize,
}

#[async_trait::async_trait]
impl Tool for TwoQuestions {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "send",
            description: "Sends the message.",
            parameters: json!({"type": "object", "properties": {}}),
        }
    }

    async fn call(&self, _arguments: serde_json::Value) -> Result<ToolOutcome, ToolError> {
        Ok(ToolOutcome::needs_confirmation(
            "Should I type the message?",
        ))
    }

    async fn call_confirmed(
        &self,
        _arguments: serde_json::Value,
    ) -> Result<ToolOutcome, ToolError> {
        Ok(match self.yes_count.fetch_add(1, Ordering::SeqCst) {
            0 => ToolOutcome::needs_confirmation("Should I click Send?"),
            _ => ToolOutcome::success("Sent", "The message was sent."),
        })
    }
}

#[tokio::test]
async fn a_question_from_a_tool_is_spoken_as_it_is() {
    let base = ScriptedModel::with_replies(vec![
        vec![
            ModelEvent::ToolCall(ToolCall {
                id: "1".into(),
                name: "send".into(),
                arguments: json!({}),
            }),
            finished(FinishReason::ToolCall),
        ],
        vec![
            ModelEvent::Text("Sent it.".into()),
            finished(FinishReason::EndOfTurn),
        ],
    ]);
    let mut registry = Registry::default();
    registry.register(TwoQuestions {
        yes_count: AtomicUsize::new(0),
    });
    let agent = Agent::new(base.clone(), Vec::new(), Arc::new(registry));

    let first = turn(&agent, "send hello").await;
    assert!(first.contains(&TurnEvent::Text("Should I type the message?".into())));
    assert_eq!(
        base.requests().len(),
        1,
        "the model writes no reply to a question"
    );

    let second = turn(&agent, "yes").await;
    assert!(second.contains(&TurnEvent::Text("Should I click Send?".into())));
    assert_eq!(base.requests().len(), 1);

    let third = turn(&agent, "yes").await;
    assert!(third.contains(&TurnEvent::Text("Sent it.".into())));
    assert_eq!(base.requests().len(), 2);
}

/// Gives back what it was asked to do.
struct Echo;

#[async_trait::async_trait]
impl Tool for Echo {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "echo",
            description: "Repeats the task.",
            parameters: json!({"type": "object", "properties": {"task": {"type": "string"}}}),
        }
    }

    async fn call(&self, arguments: serde_json::Value) -> Result<ToolOutcome, ToolError> {
        let task = arguments["task"].as_str().unwrap_or_default().to_owned();
        Ok(ToolOutcome::success("Done", format!("did: {task}")))
    }
}

fn chosen(name: &str) -> ToolCall {
    ToolCall {
        id: "suggestion-1".into(),
        name: name.into(),
        arguments: json!({"task": "fill the keys"}),
    }
}

async fn run_chosen(agent: &Agent, call: ToolCall) -> Vec<TurnEvent> {
    let mut events = Vec::new();
    let result = agent
        .run_chosen(
            "I chose: Fill 2 keys",
            call,
            CancellationToken::new(),
            |event| events.push(event),
        )
        .await;
    assert!(result.is_ok(), "{result:?}");
    events
}

#[tokio::test]
async fn a_chosen_call_runs_first_and_the_model_reports_its_result() {
    let base = ScriptedModel::with_replies(vec![vec![
        ModelEvent::Text("I filled the keys.".into()),
        finished(FinishReason::EndOfTurn),
    ]]);
    let mut registry = Registry::default();
    registry.register(Echo);
    let agent = Agent::new(base.clone(), Vec::new(), Arc::new(registry));

    let events = run_chosen(&agent, chosen("echo")).await;
    assert!(matches!(events.first(), Some(TurnEvent::ToolCall(call)) if call.name == "echo"));
    assert!(events.contains(&TurnEvent::Text("I filled the keys.".into())));
    assert_eq!(
        events.last(),
        Some(&TurnEvent::Finished(FinishReason::EndOfTurn))
    );

    let requests = base.requests();
    assert_eq!(requests.len(), 1);
    assert!(matches!(
        requests[0].transcript.as_slice(),
        [
            Entry::User(request),
            Entry::Assistant(reply),
            Entry::ToolResults(results),
        ] if request.ends_with("I chose: Fill 2 keys")
            && reply.tool_calls[0].id == "suggestion-1"
            && results[0].call_id == "suggestion-1"
            && results[0].content == "did: fill the keys"
    ));
}

#[tokio::test]
async fn a_question_from_a_chosen_call_waits_for_a_spoken_yes() {
    let base = ScriptedModel::with_replies(vec![vec![
        ModelEvent::Text("Sent it.".into()),
        finished(FinishReason::EndOfTurn),
    ]]);
    let mut registry = Registry::default();
    registry.register(TwoQuestions {
        yes_count: AtomicUsize::new(1),
    });
    let agent = Agent::new(base.clone(), Vec::new(), Arc::new(registry));

    let first = run_chosen(&agent, chosen("send")).await;
    assert!(first.contains(&TurnEvent::Text("Should I type the message?".into())));
    assert!(base.requests().is_empty());

    let second = turn(&agent, "yes").await;
    assert!(second.contains(&TurnEvent::Text("Sent it.".into())));
}

#[tokio::test]
async fn context_probe_proposes_without_running_or_reusing_evidence()
-> Result<(), suja_agent::AgentError> {
    let call = chosen("echo");
    let model = ScriptedModel::with_replies(vec![
        vec![
            ModelEvent::ToolCall(call.clone()),
            finished(FinishReason::ToolCall),
        ],
        vec![
            ModelEvent::Text("UNKNOWN".into()),
            finished(FinishReason::EndOfTurn),
        ],
    ]);
    let mut tools = Registry::default();
    tools.register(Echo);
    let agent = Agent::new(model.clone(), Vec::new(), Arc::new(tools));
    let question = "What failed here?";
    let report = agent
        .first_action_with_context(question, Some("1: run echo"), CancellationToken::new())
        .await?;
    assert!(!report.completed());
    assert_eq!(report.tool_calls, [call]);
    assert_eq!(model.requests().len(), 1);
    let next = agent
        .first_action_with_context(question, None, CancellationToken::new())
        .await?;
    assert!(next.completed());
    assert_eq!(next.spoken, "UNKNOWN");
    let requests = model.requests();
    assert!(matches!(requests.as_slice(), [first, second]
        if matches!(first.transcript.as_slice(), [Entry::User(text)] if text.contains("1: run echo"))
        && matches!(second.transcript.as_slice(), [Entry::User(text)] if !text.contains("1: run echo"))));
    Ok(())
}
