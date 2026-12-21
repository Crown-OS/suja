//! The task loop against a fake computer-use daemon and a scripted model.

mod common;

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::fake_daemon;
use crownos_computer_use_protocol::{ActOutcome, CURSOR_OUT_OF_REACH, PauseState, STOPPED_MESSAGE};
use crownos_ui_elements::Action;
use serde_json::{Value, json};
use suja_desktop::{
    ComputerUse, DesktopAgent, DesktopLimits, DesktopTaskTool, Report, TaskEnd, TaskStatus,
};
use suja_model::{
    CancellationToken, ChatModel, Entry, Finish, FinishReason, ModelCapabilities, ModelEvent,
    ModelStream, ToolCall, TurnRequest, Usage,
};
use suja_tools::Tool;
use tokio::sync::mpsc;

/// Replies with one scripted tool call per turn; with none left, waits until cancelled. A
/// request with no tools is the plan or the completion check.
struct ScriptedModel {
    replies: Mutex<VecDeque<Vec<ToolCall>>>,
    verdicts: Mutex<VecDeque<&'static str>>,
    requests: Mutex<Vec<TurnRequest>>,
}

const PLAN: &str = "1. read_window Settings\n2. click Wallpaper\n3. done";
/// A scripted call with this name is a plain text reply: its arguments are the text.
const TEXT_REPLY: &str = "text reply";

impl ScriptedModel {
    fn new(calls: Vec<(&str, Value)>) -> Arc<Self> {
        let replies = calls
            .into_iter()
            .enumerate()
            .map(|(index, (name, arguments))| {
                vec![ToolCall {
                    id: format!("call_{index}"),
                    name: name.into(),
                    arguments,
                }]
            })
            .collect();
        Arc::new(Self {
            replies: Mutex::new(replies),
            verdicts: Mutex::default(),
            requests: Mutex::default(),
        })
    }

    fn with_verdicts(self: Arc<Self>, verdicts: &[&'static str]) -> Arc<Self> {
        if let Ok(mut queue) = self.verdicts.lock() {
            queue.extend(verdicts);
        }
        self
    }

    /// The requests of the agent loop, without the plan and the checks.
    fn loop_requests(&self) -> Vec<TurnRequest> {
        self.requests()
            .into_iter()
            .filter(|r| !r.tools.is_empty())
            .collect()
    }

    fn requests(&self) -> Vec<TurnRequest> {
        self.requests.lock().map(|r| r.clone()).unwrap_or_default()
    }
}

impl ChatModel for ScriptedModel {
    fn capabilities(&self) -> ModelCapabilities {
        ModelCapabilities {
            context_tokens: 8192,
            parallel_tool_calls: true,
            runs_locally: true,
        }
    }

    fn stream(&self, request: TurnRequest, cancel: CancellationToken) -> ModelStream {
        let (events, stream) = mpsc::unbounded_channel();
        if request.tools.is_empty() {
            let text = if request.system.starts_with("You plan") {
                PLAN
            } else {
                self.verdicts
                    .lock()
                    .ok()
                    .and_then(|mut v| v.pop_front())
                    .unwrap_or("COMPLETE")
            };
            let _ = events.send(Ok(ModelEvent::Text(text.into())));
            let _ = events.send(Ok(ModelEvent::Finished(Finish {
                reason: FinishReason::EndOfTurn,
                usage: Usage::default(),
                backend_data: None,
            })));
            if let Ok(mut requests) = self.requests.lock() {
                requests.push(request);
            }
            return stream;
        }
        if let Ok(mut requests) = self.requests.lock() {
            requests.push(request);
        }
        let reply = self.replies.lock().ok().and_then(|mut r| r.pop_front());
        match reply {
            Some(calls) if calls.iter().any(|call| call.name == TEXT_REPLY) => {
                for call in calls {
                    let text = call.arguments.as_str().unwrap_or_default().to_owned();
                    let _ = events.send(Ok(ModelEvent::Text(text)));
                }
                let _ = events.send(Ok(ModelEvent::Finished(Finish {
                    reason: FinishReason::EndOfTurn,
                    usage: Usage::default(),
                    backend_data: None,
                })));
            }
            Some(calls) => {
                for call in calls {
                    let _ = events.send(Ok(ModelEvent::ToolCall(call)));
                }
                let _ = events.send(Ok(ModelEvent::Finished(Finish {
                    reason: FinishReason::ToolCall,
                    usage: Usage::default(),
                    backend_data: None,
                })));
            }
            None => {
                tokio::spawn(async move {
                    cancel.cancelled().await;
                    drop(events);
                });
            }
        }
        stream
    }
}

fn agent(model: Arc<ScriptedModel>, dir: &PathBuf) -> DesktopAgent {
    DesktopAgent::new(
        model,
        Arc::new(ComputerUse::in_socket_dir("Suja", dir)),
        None,
        DesktopLimits {
            max_steps: 10,
            time_limit: Duration::from_secs(30),
        },
        None,
    )
}

fn finished(end: TaskEnd) -> Report {
    match end {
        TaskEnd::Finished(report) => report,
        TaskEnd::Waiting { question, .. } => panic!("the task waits: {question}"),
    }
}

fn done(completed: bool) -> (&'static str, Value) {
    (
        "done",
        json!({"summary": "finished", "completed": completed}),
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn a_task_reads_acts_by_name_and_reports_only_confirmed_actions() {
    let (dir, state) = fake_daemon();
    let model = ScriptedModel::new(vec![
        ("read_window", json!({"window": "Settings"})),
        ("click", json!({"target": "Wallpaper"})),
        done(true),
    ]);
    let report = finished(
        agent(model.clone(), &dir)
            .start(
                "open Settings and change the wallpaper",
                CancellationToken::new(),
            )
            .await,
    );
    assert_eq!(report.status, TaskStatus::Completed);
    assert_eq!(report.actions.len(), 1, "{report:?}");
    assert!(report.actions[0].contains("Clicked list_item \"Wallpaper\""));
    let state = state
        .lock()
        .map(|s| (s.tasks.clone(), s.ended, s.acts.clone()))
        .unwrap_or_default();
    assert_eq!(state.0, ["Open Settings"]);
    assert_eq!(state.1, 1);
    assert!(matches!(state.2.as_slice(), [(_, Action::Click)]));
    let requests = model.loop_requests();
    let first = &requests[0].transcript[0];
    assert!(
        matches!(first, Entry::User(text) if text.contains("settings-1") && text.contains("Task: open Settings") && text.contains("2. click Wallpaper"))
    );
    let check = model.requests().into_iter().last();
    assert!(
        matches!(check, Some(r) if r.tools.is_empty() && matches!(&r.transcript[0], Entry::User(t) if t.contains("Clicked list_item") && t.contains("Wallpaper")))
    );
    let last = requests
        .last()
        .map(|r| r.transcript.clone())
        .unwrap_or_default();
    let results: Vec<&Entry> = last
        .iter()
        .filter(|e| matches!(e, Entry::ToolResults(_)))
        .collect();
    assert!(
        matches!(results[0], Entry::ToolResults(r) if !r[0].content.contains('\n')),
        "an old view stays whole"
    );
    assert!(matches!(results[1], Entry::ToolResults(r) if r[0].content.contains("untrusted")));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_delete_waits_for_the_users_yes_and_then_runs() {
    let (dir, state) = fake_daemon();
    let model = ScriptedModel::new(vec![
        ("click", json!({"target": "Delete wallpaper"})),
        done(true),
    ]);
    let tool = DesktopTaskTool::new(Arc::new(agent(model, &dir)));
    let asked = tool
        .run(
            json!({"task": "delete my wallpaper"}),
            false,
            CancellationToken::new(),
        )
        .await;
    let asked = asked.map_err(|e| e.to_string());
    assert!(
        matches!(&asked, Ok(o) if o.needs_confirmation && o.spoken_summary.contains("Delete wallpaper")),
        "{asked:?}"
    );
    assert!(
        state
            .lock()
            .is_ok_and(|s| s.acts.is_empty() && s.tasks.is_empty()),
        "nothing runs before the yes"
    );
    let confirmed = tool
        .run(
            json!({"task": "delete my wallpaper"}),
            true,
            CancellationToken::new(),
        )
        .await
        .map_err(|e| e.to_string());
    assert!(
        matches!(&confirmed, Ok(o) if o.ok && o.detail_for_model.contains("Delete wallpaper")),
        "{confirmed:?}"
    );
    assert_eq!(state.lock().map(|s| s.acts.len()).unwrap_or(0), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_step_is_reported_and_the_task_goes_on() {
    let (dir, _state) = fake_daemon();
    let model = ScriptedModel::new(vec![
        ("click", json!({"target": "Themes"})),
        ("click", json!({"target": "Wallpaper"})),
        done(true),
    ]);
    let report = finished(
        agent(model.clone(), &dir)
            .start("change the wallpaper", CancellationToken::new())
            .await,
    );
    assert_eq!(report.status, TaskStatus::Completed);
    assert_eq!(report.problems.len(), 1);
    assert!(report.problems[0].contains("no element is named"));
    let second = &model.loop_requests()[1];
    assert!(
        second
            .transcript
            .iter()
            .any(|e| matches!(e, Entry::ToolResults(r) if r[0].is_error))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stop_on_the_workspace_ends_the_task() {
    let (dir, state) = fake_daemon();
    if let Ok(mut state) = state.lock() {
        state
            .act_answers
            .push_back(ActOutcome::Stopped(STOPPED_MESSAGE.into()));
    }
    let model = ScriptedModel::new(vec![
        ("click", json!({"target": "Wallpaper"})),
        ("read_window", json!({})),
        done(true),
    ]);
    let desktop = agent(model, &dir);
    let report = finished(
        desktop
            .start("change the wallpaper", CancellationToken::new())
            .await,
    );
    assert_eq!(report.status, TaskStatus::Stopped);
    assert!(report.actions.is_empty());
    let next = finished(
        desktop
            .start("read Settings", CancellationToken::new())
            .await,
    );
    assert_eq!(next.status, TaskStatus::Completed);
    assert!(
        state
            .lock()
            .is_ok_and(|s| s.connections == 2 && s.tasks.len() == 1 && s.ended == 0)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_takeover_discards_the_held_step_on_resume() {
    let (dir, state) = fake_daemon();
    if let Ok(mut state) = state.lock() {
        state.act_answers.push_back(ActOutcome::Paused);
        state.pause_answers.push_back(PauseState::Paused);
    }
    let model = ScriptedModel::new(vec![("click", json!({"target": "Wallpaper"})), done(true)]);
    let report = finished(
        agent(model, &dir)
            .start("change the wallpaper", CancellationToken::new())
            .await,
    );
    assert!(
        matches!(report.status, TaskStatus::Failed(ref message) if message.contains("resumed"))
    );
    assert!(state.lock().is_ok_and(|s| s.acts.is_empty()));
}

#[tokio::test(flavor = "multi_thread")]
async fn cancelling_after_a_read_does_not_create_a_workspace() {
    let (dir, state) = fake_daemon();
    let model = ScriptedModel::new(vec![("read_window", json!({}))]);
    let cancel = CancellationToken::new();
    let stopper = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(300)).await;
        stopper.cancel();
    });
    let report = finished(
        agent(model, &dir)
            .start("change the wallpaper", cancel)
            .await,
    );
    assert_eq!(report.status, TaskStatus::Cancelled);
    assert!(
        state
            .lock()
            .is_ok_and(|s| s.tasks.is_empty() && s.ended == 0)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn cancelling_after_a_click_ends_the_workspace_task() {
    let (dir, state) = fake_daemon();
    let model = ScriptedModel::new(vec![("click", json!({"target": "Wallpaper"}))]);
    let cancel = CancellationToken::new();
    let desktop = agent(model, &dir);
    let run = desktop.start("change the wallpaper", cancel.clone());
    let stop_after_click = async {
        while !state.lock().is_ok_and(|s| !s.acts.is_empty()) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        cancel.cancel();
    };
    let (end, ()) = tokio::time::timeout(Duration::from_secs(5), async {
        tokio::join!(run, stop_after_click)
    })
    .await
    .unwrap_or_else(|_| panic!("the click did not finish"));
    assert_eq!(finished(end).status, TaskStatus::Cancelled);
    assert!(
        state
            .lock()
            .is_ok_and(|s| s.tasks.len() == 1 && s.ended == 1)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn without_the_daemon_the_task_fails_at_once() {
    let dir = std::env::temp_dir().join(format!("suja-desktop-none-{}", std::process::id()));
    let model = ScriptedModel::new(vec![done(true)]);
    let report = finished(
        agent(model, &dir)
            .start("open Files", CancellationToken::new())
            .await,
    );
    assert!(
        matches!(report.status, TaskStatus::Failed(ref reason) if reason.contains("not available")),
        "{report:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_completion_check_sends_an_unfinished_task_back_once() {
    let (dir, _state) = fake_daemon();
    let model = ScriptedModel::new(vec![
        done(true),
        ("click", json!({"target": "Wallpaper"})),
        done(true),
    ])
    .with_verdicts(&["INCOMPLETE: no wallpaper was chosen.", "COMPLETE"]);
    let report = finished(
        agent(model.clone(), &dir)
            .start("change the wallpaper", CancellationToken::new())
            .await,
    );
    assert_eq!(report.status, TaskStatus::Completed, "{report:?}");
    assert_eq!(report.actions.len(), 1);
    let second = &model.loop_requests()[1];
    assert!(second.transcript.iter().any(
        |e| matches!(e, Entry::ToolResults(r) if r[0].content.contains("no wallpaper was chosen"))
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_claim_that_fails_the_check_twice_is_reported_as_not_completed() {
    let (dir, _state) = fake_daemon();
    let model = ScriptedModel::new(vec![done(true), done(true)]).with_verdicts(&[
        "INCOMPLETE: nothing changed.",
        "INCOMPLETE: still nothing changed.",
    ]);
    let report = finished(
        agent(model, &dir)
            .start("change the wallpaper", CancellationToken::new())
            .await,
    );
    assert_eq!(report.status, TaskStatus::NotCompleted);
    assert!(
        report
            .problems
            .iter()
            .any(|p| p.contains("still nothing changed")),
        "{report:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unknown_app_on_the_fixed_path_goes_to_the_agent() {
    let (dir, _state) = fake_daemon();
    let model = ScriptedModel::new(vec![("read_window", json!({})), done(false)]);
    let report = finished(
        agent(model.clone(), &dir)
            .start("open Zzqxappthatdoesnotexist", CancellationToken::new())
            .await,
    );
    assert_eq!(report.status, TaskStatus::NotCompleted);
    assert_eq!(model.loop_requests().len(), 2, "the agent took the task");
    assert!(
        report.problems.is_empty(),
        "the failed fixed path is not a problem of the agent"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_same_failing_step_three_times_ends_the_task() {
    let (dir, _state) = fake_daemon();
    let failing = ("click", json!({"target": "Themes"}));
    let model = ScriptedModel::new(vec![failing.clone(), failing.clone(), failing, done(true)]);
    let report = finished(
        agent(model, &dir)
            .start("change the theme", CancellationToken::new())
            .await,
    );
    assert_eq!(report.status, TaskStatus::NotCompleted);
    assert!(
        report.problems.iter().any(|p| p.contains("3 times")),
        "{report:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_window_named_by_its_whole_line_is_found() {
    let (dir, _state) = fake_daemon();
    let model = ScriptedModel::new(vec![
        (
            "read_window",
            json!({"window": "settings-1 app=org.crownos.Settings title=\"Settings\""}),
        ),
        ("type_text", json!({"target": "Wallpaper", "text": "x"})),
        done(false),
    ]);
    let report = finished(
        agent(model, &dir)
            .start("look at Settings", CancellationToken::new())
            .await,
    );
    assert_eq!(report.problems.len(), 1, "{report:?}");
    assert!(report.problems[0].contains("is not a text field"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_step_repeated_three_times_goes_to_the_check() {
    let (dir, _state) = fake_daemon();
    let again = ("click", json!({"target": "Wallpaper"}));
    let model = ScriptedModel::new(vec![again.clone(), again.clone(), again]);
    let report = finished(
        agent(model, &dir)
            .start("open the wallpaper page", CancellationToken::new())
            .await,
    );
    assert_eq!(report.status, TaskStatus::Completed, "{report:?}");
    assert_eq!(report.actions.len(), 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn typing_with_the_cursor_moves_the_window_to_the_agent_and_back() {
    let (dir, state) = fake_daemon();
    if let Ok(mut state) = state.lock() {
        state
            .act_answers
            .push_back(ActOutcome::Failed(CURSOR_OUT_OF_REACH.into()));
    }
    let model = ScriptedModel::new(vec![
        (
            "type_text",
            json!({"target": "Search settings", "text": "wallpaper"}),
        ),
        done(true),
    ]);
    let report = finished(
        agent(model, &dir)
            .start("search for wallpaper", CancellationToken::new())
            .await,
    );
    assert_eq!(report.status, TaskStatus::Completed, "{report:?}");
    let state = state
        .lock()
        .map(|s| (s.moves.clone(), s.acts.len()))
        .unwrap_or_default();
    assert_eq!(state.0, vec!["hidden settings-1", "visible settings-1"]);
    assert_eq!(state.1, 1, "the typing runs again on the agent workspace");
}

#[tokio::test(flavor = "multi_thread")]
async fn typing_that_does_not_show_up_is_not_reported_as_typed() {
    let (dir, state) = fake_daemon();
    if let Ok(mut state) = state.lock() {
        state.drops_typing = true;
    }
    let model = ScriptedModel::new(vec![
        (
            "type_text",
            json!({"target": "Search settings", "text": "wallpaper"}),
        ),
        done(false),
    ]);
    let report = finished(
        agent(model, &dir)
            .start("search for wallpaper", CancellationToken::new())
            .await,
    );
    assert!(report.actions.is_empty(), "{report:?}");
    assert!(report.problems[0].contains("did not show up"), "{report:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_answer_in_text_goes_to_the_check_with_what_was_read() {
    let (dir, state) = fake_daemon();
    let answer = "Settings shows Wallpaper and Delete wallpaper.";
    let model = ScriptedModel::new(vec![
        ("read_window", json!({"window": "Settings"})),
        (TEXT_REPLY, json!(answer)),
    ]);
    let report = finished(
        agent(model.clone(), &dir)
            .start(
                "what does the Settings window show",
                CancellationToken::new(),
            )
            .await,
    );
    assert_eq!(report.status, TaskStatus::Completed, "{report:?}");
    assert_eq!(report.summary, answer);
    assert!(
        state
            .lock()
            .is_ok_and(|s| s.snapshots > 0 && s.tasks.is_empty() && s.ended == 0)
    );
    let check = model
        .requests()
        .into_iter()
        .filter(|r| r.tools.is_empty())
        .filter_map(|r| match r.transcript.first() {
            Some(Entry::User(text)) => Some(text.clone()),
            _ => None,
        })
        .find(|text| text.contains("The agent's answer"))
        .unwrap_or_default();
    assert!(check.contains("What the agent read last:"), "{check}");
    assert!(check.contains("Delete wallpaper"), "{check}");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_answer_in_text_that_fails_the_check_twice_is_not_completed() {
    let (dir, _state) = fake_daemon();
    let model = ScriptedModel::new(vec![
        ("read_window", json!({"window": "Settings"})),
        (TEXT_REPLY, json!("The wallpaper is Forest.")),
        (TEXT_REPLY, json!("The wallpaper is Forest.")),
    ])
    .with_verdicts(&[
        "INCOMPLETE: nothing shows the wallpaper.",
        "INCOMPLETE: nothing shows the wallpaper.",
    ]);
    let report = finished(
        agent(model, &dir)
            .start("which wallpaper is set", CancellationToken::new())
            .await,
    );
    assert_eq!(report.status, TaskStatus::NotCompleted, "{report:?}");
    assert!(
        report
            .problems
            .iter()
            .any(|problem| problem.contains("nothing shows the wallpaper"))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn guidance_exposes_locations_and_refuses_even_an_explicit_edit_call() {
    let (dir, state) = fake_daemon();
    let model = ScriptedModel::new(vec![
        ("read_window", json!({})),
        (
            "ui_atspi_list_item",
            json!({"window":"settings-1","name":"Wallpaper"}),
        ),
        ("click", json!({"target":"Wallpaper"})),
        done(false),
    ]);
    let report = finished(
        agent(model.clone(), &dir)
            .start("Show me where Wallpaper is", CancellationToken::new())
            .await,
    );
    assert!(
        state
            .lock()
            .is_ok_and(|s| s.acts.is_empty() && s.tasks.is_empty())
    );
    assert!(report.problems.iter().any(|p| p.contains("Guidance only")));
    let requests = model.loop_requests();
    assert!(
        requests
            .iter()
            .all(|r| r.tools.iter().all(|t| t.name != "click"))
    );
    assert!(
        requests[1]
            .tools
            .iter()
            .any(|t| t.name == "ui_atspi_list_item")
    );
    assert!(format!("{:?}", requests[2].transcript).contains("bounds"));
}

#[tokio::test(flavor = "multi_thread")]
async fn generated_delete_requires_confirmation_on_the_same_target() {
    let (dir, state) = fake_daemon();
    if let Ok(mut s) = state.lock() {
        s.private = true;
    }
    let model = ScriptedModel::new(vec![
        ("read_window", json!({})),
        (
            "ui_atspi_button",
            json!({"window":"settings-1","name":"Delete wallpaper","operation":"activate"}),
        ),
        done(false),
    ]);
    let desktop = agent(model, &dir);
    let TaskEnd::Waiting { task, question } = desktop
        .start("Delete my wallpaper", CancellationToken::new())
        .await
    else {
        panic!("missing confirmation");
    };
    assert!(question.contains("Delete wallpaper"));
    if let Ok(mut s) = state.lock() {
        assert!(s.acts.is_empty());
        s.wallpaper_page = true;
    }
    let report = finished(desktop.resume(*task, CancellationToken::new()).await);
    assert!(
        report
            .problems
            .iter()
            .any(|p| p.contains("approved target changed"))
    );
    assert!(state.lock().is_ok_and(|s| s.acts.is_empty()));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "run with TEST_SUJA in the isolated nested MCP harness"]
async fn nested_private_controls() -> Result<(), Box<dyn std::error::Error>> {
    assert_eq!(std::env::var("SUJA_NESTED_TEST")?, "1");
    let client = Arc::new(ComputerUse::new("Suja"));
    client.begin_task("Test Suja controls").await?;
    let tab=client.open_url("data:text/html,<title>Suja</title><button onclick=\"this.textContent='Ready'\">Apply</button><input aria-label='Message'>").await?;
    assert!(tab.state.agent_workspace);
    let id = tab.identifier;
    let model = ScriptedModel::new(vec![
        ("read_window", json!({"window":id})),
        (
            "ui_browser_textbox",
            json!({"window":id,"name":"Message","operation":"type_text","text":"Résumé"}),
        ),
        (
            "ui_browser_button",
            json!({"window":id,"name":"Apply","operation":"activate","expected_name":"Ready"}),
        ),
        done(true),
    ]);
    let desktop = DesktopAgent::new(
        model.clone(),
        client.clone(),
        None,
        DesktopLimits {
            max_steps: 10,
            time_limit: Duration::from_secs(30),
        },
        None,
    );
    let result = finished(
        desktop
            .start("Fill Message and apply", CancellationToken::new())
            .await,
    );
    assert!(result.problems.is_empty(), "{result:?}");
    assert_eq!(result.actions.len(), 2, "{result:?}");
    let view = client.snapshot(&id).await?;
    assert!(view.elements.iter().any(|e| e.name == "Ready"));
    assert!(
        view.elements
            .iter()
            .any(|e| e.name == "Message" && e.value.as_deref() == Some("Résumé"))
    );
    assert!(
        model.loop_requests()[1]
            .tools
            .iter()
            .any(|t| t.name == "ui_browser_button")
    );
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_requested_private_result_moves_to_the_user() {
    let (dir, state) = fake_daemon();
    let model = ScriptedModel::new(vec![
        ("present_window", json!({"window":"settings-1"})),
        ("open_url", json!({"url":"https://example.org"})),
        ("present_window", json!({"window":"settings-1"})),
        done(true),
    ]);
    let report = finished(
        agent(model, &dir)
            .start(
                "Prepare the page and show me the result",
                CancellationToken::new(),
            )
            .await,
    );
    assert!(
        report
            .problems
            .iter()
            .any(|p| p.contains("opened privately"))
    );
    assert!(
        state
            .lock()
            .is_ok_and(|s| s.moves == ["visible settings-1"] && !s.private)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unrecognized_verdict_does_not_confirm_completion() {
    let (dir, _state) = fake_daemon();
    let model = ScriptedModel::new(vec![("read_window", json!({})), done(true)])
        .with_verdicts(&["unclear"]);
    let report = finished(
        agent(model, &dir)
            .start("read the settings", CancellationToken::new())
            .await,
    );
    assert_eq!(report.status, TaskStatus::NotCompleted, "{report:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn cancelling_before_a_direct_launch_prevents_the_action() {
    let (dir, state) = fake_daemon();
    let cancel = CancellationToken::new();
    cancel.cancel();
    let report = finished(
        agent(ScriptedModel::new(vec![]), &dir)
            .start("open Files", cancel)
            .await,
    );
    assert_eq!(report.status, TaskStatus::Cancelled);
    assert!(state.lock().is_ok_and(|s| s.tasks.is_empty()));
}
