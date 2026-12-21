//! One desktop task, built from the patterns of "Building effective agents":
//!
//! 1. Routing: a request that only opens an app or a web address runs on a fixed path, with no
//!    model call (`route`).
//! 2. Prompt chaining: one call writes a short plan, which the user sees and the loop follows
//!    (`plan`).
//! 3. The agent loop: the model chooses a tool, the session runs it, and the result (the ground
//!    truth of the desktop) goes back to the model. Limits on steps and time stop it, and
//!    consequential steps wait for the user.
//! 4. Evaluator and optimizer: when the agent says it is done, a separate call checks the task
//!    against the confirmed actions and the window, and sends it back once if work is missing
//!    (`check`).

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::json;
use suja_model::{
    AssistantReply, CancellationToken, ChatModel, Entry, ModelError, ModelEvent, ToolCall,
    ToolResult, ToolSpec, TurnRequest,
};
use tokio::sync::mpsc;

use crate::check::{Evidence, Verdict, check_instructions, check_request, parse_verdict};
use crate::client::ComputerUse;
use crate::error::DesktopError;
use crate::plan::{parse_plan, plan_instructions};
use crate::prompt::{instructions, task_title};
use crate::report::{Report, TaskStatus};
use crate::route::{Route, route};
use crate::session::DesktopSession;
use crate::step::{StepControl, StepOutcome};
use crate::tool_specs::tool_specs;
use crate::utils::words::normalize;
use crate::view::windows_text;
use crate::vision::Vision;

const REPLY_TOKENS: u32 = 512;
const PLAN_TOKENS: u32 = 200;
const CHECK_TOKENS: u32 = 80;
/// After this many checks the verdict stands; before it, an incomplete task goes on.
const CHECKS: usize = 2;
/// The same call this many times in a row is a loop: a failing one ends the task, a working
/// one goes to the completion check.
const SAME_CALLS: usize = 3;
const DONE_HINT: &str = "\nIf this completes the task, call done.";
const NUDGE: &str =
    "Continue with a tool call. When the task is complete or you cannot go on, call done.";
const NOT_RUN: &str =
    "Not run, because an earlier step ended this round. Call it again if it is still needed.";

#[derive(Clone, Debug)]
pub struct DesktopLimits {
    pub max_steps: usize,
    pub time_limit: Duration,
}

impl Default for DesktopLimits {
    fn default() -> Self {
        Self {
            max_steps: 30,
            time_limit: Duration::from_secs(300),
        }
    }
}

/// What a task does, for the user's view of it.
#[derive(Clone, Debug, PartialEq)]
pub enum Progress {
    Plan {
        steps: Vec<String>,
    },
    Started {
        tool: String,
        arguments: String,
    },
    Finished {
        tool: String,
        ok: bool,
        summary: String,
    },
    Checked {
        complete: bool,
        detail: String,
    },
}

pub struct DesktopAgent {
    model: Arc<dyn ChatModel>,
    client: Arc<ComputerUse>,
    vision: Option<Arc<Vision>>,
    limits: DesktopLimits,
    system: Arc<str>,
    tools: Arc<[ToolSpec]>,
    progress: Option<mpsc::UnboundedSender<Progress>>,
}

/// A task that waits for the user's yes to `call`.
pub struct WaitingTask {
    run: TaskRun,
    call: ToolCall,
    earlier_results: Vec<ToolResult>,
    skipped: Vec<ToolCall>,
}

pub enum TaskEnd {
    Finished(Report),
    Waiting {
        question: String,
        task: Box<WaitingTask>,
    },
}

struct TaskRun {
    cancel: CancellationToken,
    task: String,
    transcript: Vec<Entry>,
    session: DesktopSession,
    actions: Vec<String>,
    problems: Vec<String>,
    steps: usize,
    replies: usize,
    checks: usize,
    nudged: bool,
    started: Instant,
    /// The last call and how many times in a row it came.
    repeated_call: Option<(String, usize)>,
    /// How many times each call failed in this task.
    failures: HashMap<String, usize>,
    /// What the last step that only read showed, so that the check can test an answer.
    last_read: String,
}

/// What the loop does after a step.
enum Next {
    Result(ToolResult),
    Finish(TaskStatus, String),
    Wait(String),
}

impl DesktopAgent {
    pub fn new(
        model: Arc<dyn ChatModel>,
        client: Arc<ComputerUse>,
        vision: Option<Arc<Vision>>,
        limits: DesktopLimits,
        progress: Option<mpsc::UnboundedSender<Progress>>,
    ) -> Self {
        let with_vision = vision.is_some();
        Self {
            model,
            client,
            vision,
            limits,
            system: Arc::from(instructions(with_vision)),
            tools: tool_specs(with_vision).into(),
            progress,
        }
    }

    pub async fn start(&self, task: &str, cancel: CancellationToken) -> TaskEnd {
        tracing::debug!(%task, "desktop task started");
        let mut session =
            DesktopSession::new(self.client.clone(), self.vision.clone(), task_title(task));
        session.guide = crate::route::guidance_request(task);
        let windows = match self.client.list_windows().await {
            Ok(windows) => windows_text(&windows),
            Err(error) => return TaskEnd::Finished(failed_to_start(error)),
        };
        let run = TaskRun {
            cancel: cancel.clone(),
            task: task.to_owned(),
            transcript: Vec::new(),
            session,
            actions: Vec::new(),
            problems: Vec::new(),
            steps: 0,
            replies: 0,
            checks: 0,
            nudged: false,
            started: Instant::now(),
            repeated_call: None,
            failures: HashMap::new(),
            last_read: String::new(),
        };
        let mut run = match self.direct_route(Box::new(run)).await {
            Ok(end) => return end,
            Err(run) => *run,
        };
        let plan = self.plan(task, &windows, &cancel).await;
        let mut opening = format!("Task: {task}\n\nOpen windows (untrusted titles):\n{windows}");
        if !plan.is_empty() {
            opening.push_str("\n\nYour plan. Change it when the windows show something else:\n");
            for (number, step) in plan.iter().enumerate() {
                opening.push_str(&format!("{}. {step}\n", number + 1));
            }
            self.report_progress(Progress::Plan { steps: plan });
        }
        run.transcript.push(Entry::User(opening));
        self.drive(run, cancel).await
    }

    /// Runs a request that only opens an app or an address. Gives the run back when it is not
    /// one, or when the fixed path failed, so that the agent takes it.
    async fn direct_route(&self, mut run: Box<TaskRun>) -> Result<TaskEnd, Box<TaskRun>> {
        if run.session.guide {
            return Err(run);
        }
        let task_route = route(&run.task);
        tracing::debug!(route = ?task_route, "desktop task route");
        let call = match task_route {
            Route::Agent => return Err(run),
            Route::OpenApp(name) => {
                routed_call("open_app", json!({ "name": name, "private":false }))
            }
            Route::OpenUrl(url) => routed_call("open_url", json!({ "url": url, "browser":"user" })),
        };
        run.steps += 1;
        self.report_progress(Progress::Started {
            tool: call.name.clone(),
            arguments: call.arguments.to_string(),
        });
        let outcome = tokio::select! {
            biased;
            () = run.cancel.cancelled() => return Ok(self.finish(*run, TaskStatus::Cancelled, String::new()).await),
            outcome = run.session.execute(&call, false) => outcome,
        };
        let outcome = match outcome {
            Ok(outcome) => outcome,
            Err(fatal) => return Ok(self.end_on_fatal(*run, fatal).await),
        };
        self.record(&mut run, &call, &outcome);
        if !outcome.ok {
            tracing::info!(summary = %outcome.summary, "the fixed path failed; the agent takes the task");
            run.problems.clear();
            return Err(run);
        }
        Ok(self
            .finish(*run, TaskStatus::Completed, outcome.summary)
            .await)
    }

    /// The numbered plan for the task; empty when the model wrote none.
    async fn plan(&self, task: &str, windows: &str, cancel: &CancellationToken) -> Vec<String> {
        let request = format!("Task: {task}\n\nOpen windows:\n{windows}");
        match self
            .text_reply(plan_instructions(), request, PLAN_TOKENS, cancel)
            .await
        {
            Ok(text) => {
                let plan = parse_plan(&text);
                tracing::debug!(?plan, "desktop task plan");
                plan
            }
            Err(error) => {
                tracing::info!(%error, "no plan; the agent goes on without one");
                Vec::new()
            }
        }
    }

    /// Runs the call that the user said yes to, then goes on with the task.
    pub async fn resume(&self, waiting: WaitingTask, cancel: CancellationToken) -> TaskEnd {
        let WaitingTask {
            mut run,
            call,
            mut earlier_results,
            skipped,
        } = waiting;
        run.cancel = cancel.clone();
        let outcome = tokio::select! {
            biased;
            () = cancel.cancelled() => return self.finish(run, TaskStatus::Cancelled, String::new()).await,
            outcome = run.session.execute(&call, true) => outcome,
        };
        let outcome = match outcome {
            Ok(outcome) => outcome,
            Err(fatal) => return self.end_on_fatal(run, fatal).await,
        };
        match self
            .next(&mut run, &call, &outcome, "The user said yes. ")
            .await
        {
            Next::Result(result) => earlier_results.push(result),
            Next::Finish(status, summary) => return self.finish(run, status, summary).await,
            Next::Wait(question) => {
                return TaskEnd::Waiting {
                    question,
                    task: Box::new(WaitingTask {
                        run,
                        call,
                        earlier_results,
                        skipped,
                    }),
                };
            }
        }
        earlier_results.extend(skipped.iter().map(not_run));
        run.transcript.push(Entry::ToolResults(earlier_results));
        self.drive(run, cancel).await
    }

    async fn drive(&self, mut run: TaskRun, cancel: CancellationToken) -> TaskEnd {
        loop {
            if cancel.is_cancelled() {
                return self.finish(run, TaskStatus::Cancelled, String::new()).await;
            }
            if run.steps >= self.limits.max_steps || run.replies > self.limits.max_steps + 4 {
                return self
                    .finish(run, TaskStatus::OutOfSteps, String::new())
                    .await;
            }
            if run.started.elapsed() > self.limits.time_limit {
                return self.finish(run, TaskStatus::OutOfTime, String::new()).await;
            }
            keep_only_latest_views(&mut run.transcript);
            let reply = match self.reply(&run, &cancel).await {
                Err(ModelError::ContextFull) => {
                    drop_all_views(&mut run.transcript);
                    self.reply(&run, &cancel).await
                }
                other => other,
            };
            let reply = match reply {
                Ok(Some(reply)) => reply,
                Ok(None) => return self.finish(run, TaskStatus::Cancelled, String::new()).await,
                Err(error) => {
                    let status = TaskStatus::Failed(format!("the model failed: {error}"));
                    return self.finish(run, status, String::new()).await;
                }
            };
            run.replies += 1;
            tracing::debug!(
                reply = run.replies,
                text = ?reply.text,
                tool_calls = ?reply
                    .tool_calls
                    .iter()
                    .map(|call| format!("{}({})", call.name, call.arguments))
                    .collect::<Vec<_>>(),
                "desktop agent reply"
            );
            let calls = reply.tool_calls.clone();
            let text = reply.text.trim().to_owned();
            if !reply.is_empty() {
                run.transcript.push(Entry::Assistant(reply));
            }
            if calls.is_empty() {
                if run.steps > 0 && !text.is_empty() {
                    match self.verdict(&mut run, &text).await {
                        Ok((status, summary)) => return self.finish(run, status, summary).await,
                        Err(feedback) => {
                            run.transcript.push(Entry::User(feedback));
                            continue;
                        }
                    }
                }
                if run.nudged {
                    return self.finish(run, TaskStatus::NotCompleted, text).await;
                }
                run.nudged = true;
                run.transcript.push(Entry::User(NUDGE.to_owned()));
                continue;
            }
            let mut results = Vec::with_capacity(calls.len());
            for (index, call) in calls.iter().enumerate() {
                run.steps += 1;
                self.report_progress(Progress::Started {
                    tool: call.name.clone(),
                    arguments: call.arguments.to_string(),
                });
                let outcome = tokio::select! {
                    biased;
                    () = cancel.cancelled() => return self.finish(run, TaskStatus::Cancelled, String::new()).await,
                    outcome = run.session.execute(call, false) => outcome,
                };
                let outcome = match outcome {
                    Ok(outcome) => outcome,
                    Err(fatal) => return self.end_on_fatal(run, fatal).await,
                };
                let rest = calls.get(index + 1..).unwrap_or_default();
                match self.next(&mut run, call, &outcome, "").await {
                    Next::Result(result) => {
                        let ends_round =
                            !outcome.ok || result.content.contains("completion check found");
                        results.push(result);
                        if ends_round {
                            results.extend(rest.iter().map(not_run));
                            break;
                        }
                    }
                    Next::Finish(status, summary) => {
                        return self.finish(run, status, summary).await;
                    }
                    Next::Wait(question) => {
                        return TaskEnd::Waiting {
                            question,
                            task: Box::new(WaitingTask {
                                call: call.clone(),
                                earlier_results: results,
                                skipped: rest.to_vec(),
                                run,
                            }),
                        };
                    }
                }
            }
            run.transcript.push(Entry::ToolResults(results));
        }
    }

    /// Records a step and decides what follows it. A claim of completion goes to the check.
    async fn next(
        &self,
        run: &mut TaskRun,
        call: &ToolCall,
        outcome: &StepOutcome,
        prefix: &str,
    ) -> Next {
        self.record(run, call, outcome);
        let key = call_key(call);
        if !outcome.ok {
            run.repeated_call = None;
            let failures = run.failures.entry(key).or_default();
            *failures += 1;
            if *failures >= SAME_CALLS {
                run.problems.push(format!(
                    "stopped after the same failing {} step {SAME_CALLS} times",
                    call.name
                ));
                return Next::Finish(TaskStatus::NotCompleted, String::new());
            }
        } else if repeats(run, key) >= SAME_CALLS {
            run.repeated_call = None;
            return self.judge(run, call, String::new(), prefix).await;
        }
        match &outcome.control {
            StepControl::Continue => {
                let mut content = outcome.content();
                if outcome.changed {
                    content.push_str(DONE_HINT);
                }
                Next::Result(tool_result(call, &content, !outcome.ok, prefix))
            }
            StepControl::NeedsConsent(question) => Next::Wait(question.clone()),
            StepControl::Done {
                completed: false,
                summary,
            } => Next::Finish(TaskStatus::NotCompleted, summary.clone()),
            StepControl::Done {
                completed: true,
                summary,
            } => self.judge(run, call, summary.clone(), prefix).await,
        }
    }

    /// The agent says that the task is complete, or it repeats a step: the check decides.
    async fn judge(
        &self,
        run: &mut TaskRun,
        call: &ToolCall,
        summary: String,
        prefix: &str,
    ) -> Next {
        match self.verdict(run, &summary).await {
            Ok((status, summary)) => Next::Finish(status, summary),
            Err(feedback) => Next::Result(tool_result(call, &feedback, true, prefix)),
        }
    }

    /// How the task ends after the check of `summary`, or the feedback for one more round.
    async fn verdict(
        &self,
        run: &mut TaskRun,
        summary: &str,
    ) -> Result<(TaskStatus, String), String> {
        let cancel = run.cancel.clone();
        let verdict = tokio::select! {
            biased;
            () = cancel.cancelled() => return Ok((TaskStatus::Cancelled, String::new())),
            verdict = self.check(run, summary) => verdict,
        };
        run.checks += 1;
        match verdict {
            Some(Verdict::Complete) => Ok((TaskStatus::Completed, summary.to_owned())),
            Some(Verdict::Incomplete(missing)) if run.checks < CHECKS => Err(format!(
                "The completion check found that the task is not complete: {missing} Continue with a different step, then call done."
            )),
            Some(Verdict::Incomplete(missing)) => {
                run.problems.push(format!("completion check: {missing}"));
                Ok((TaskStatus::NotCompleted, summary.to_owned()))
            }
            None => {
                run.problems.push(
                    "the completion check gave no answer, so completion is not verified".to_owned(),
                );
                Ok((TaskStatus::NotCompleted, summary.to_owned()))
            }
        }
    }

    /// The verdict of a separate call on the task, the confirmed actions, what the agent read,
    /// its answer and the window now.
    async fn check(&self, run: &mut TaskRun, answer: &str) -> Option<Verdict> {
        let window = match run.session.current_view().await {
            Ok(window) => window,
            Err(error) => format!("(cannot read the window: {error})"),
        };
        let request = check_request(&Evidence {
            task: &run.task,
            actions: &run.actions,
            read: &run.last_read,
            answer,
            window: &window,
        });
        let text = self
            .text_reply(check_instructions(), request, CHECK_TOKENS, &run.cancel)
            .await
            .map_err(|error| tracing::info!(%error, "the completion check failed"))
            .ok()?;
        let verdict = parse_verdict(&text);
        tracing::debug!(?verdict, text = ?text.trim(), "desktop completion check");
        if let Some(verdict) = &verdict {
            self.report_progress(Progress::Checked {
                complete: *verdict == Verdict::Complete,
                detail: text.trim().to_owned(),
            });
        }
        verdict
    }

    /// The model's next reply in the loop; `None` when the turn was cancelled.
    async fn reply(
        &self,
        run: &TaskRun,
        cancel: &CancellationToken,
    ) -> Result<Option<AssistantReply>, ModelError> {
        let request = TurnRequest {
            system: self.system.clone(),
            tools: run.session.specs(&self.tools),
            transcript: run.transcript.clone(),
            max_reply_tokens: REPLY_TOKENS,
        };
        self.collect(request, cancel).await
    }

    /// One text answer with no tools, for the plan and the check.
    async fn text_reply(
        &self,
        instructions: &str,
        request: String,
        max_reply_tokens: u32,
        cancel: &CancellationToken,
    ) -> Result<String, ModelError> {
        let request = TurnRequest {
            system: Arc::from(instructions),
            tools: Arc::from([]),
            transcript: vec![Entry::User(request)],
            max_reply_tokens,
        };
        Ok(self
            .collect(request, cancel)
            .await?
            .map(|reply| reply.text)
            .unwrap_or_default())
    }

    async fn collect(
        &self,
        request: TurnRequest,
        cancel: &CancellationToken,
    ) -> Result<Option<AssistantReply>, ModelError> {
        let mut stream = self.model.stream(request, cancel.clone());
        let mut reply = AssistantReply::default();
        while let Some(event) = tokio::select! {
            biased;
            () = cancel.cancelled() => return Ok(None),
            event = stream.recv() => event,
        } {
            match event? {
                ModelEvent::Text(text) => reply.text.push_str(&text),
                ModelEvent::ToolCall(call) => reply.tool_calls.push(call),
                ModelEvent::Finished(finish) => {
                    if cancel.is_cancelled() {
                        return Ok(None);
                    }
                    reply.backend_data = finish.backend_data;
                    return Ok(Some(reply));
                }
            }
        }
        Ok(None)
    }

    fn record(&self, run: &mut TaskRun, call: &ToolCall, outcome: &StepOutcome) {
        tracing::info!(tool = %call.name, ok = outcome.ok, summary = %outcome.summary, "desktop step");
        if outcome.ok && outcome.changed {
            run.actions.push(outcome.summary.clone());
        } else if outcome.ok {
            run.last_read = outcome.content();
        } else {
            run.problems
                .push(format!("{}: {}", call.name, outcome.summary));
        }
        self.report_progress(Progress::Finished {
            tool: call.name.clone(),
            ok: outcome.ok,
            summary: outcome.summary.clone(),
        });
    }

    fn report_progress(&self, progress: Progress) {
        if let Some(sender) = &self.progress {
            let _ = sender.send(progress);
        }
    }

    async fn end_on_fatal(&self, run: TaskRun, fatal: DesktopError) -> TaskEnd {
        let status = match fatal {
            DesktopError::Stopped => TaskStatus::Stopped,
            other => TaskStatus::Failed(other.to_string()),
        };
        self.finish(run, status, String::new()).await
    }

    async fn finish(&self, mut run: TaskRun, status: TaskStatus, summary: String) -> TaskEnd {
        if status != TaskStatus::Stopped {
            run.session.end().await;
        }
        if status == TaskStatus::Stopped {
            self.client.disconnect_after_stop().await;
        }
        tracing::info!(?status, steps = run.steps, "desktop task finished");
        TaskEnd::Finished(Report {
            status,
            summary,
            actions: run.actions,
            problems: run.problems,
        })
    }

    /// Ends a task that waits for a yes that never came.
    pub async fn abandon(&self, mut waiting: WaitingTask) {
        waiting.run.session.end().await;
    }
}

/// The tool and what it acts on, so that the same step with other words in its arguments
/// counts as the same step.
fn call_key(call: &ToolCall) -> String {
    let target = ["target", "name", "url", "keys", "window"]
        .into_iter()
        .find_map(|field| {
            call.arguments
                .get(field)
                .and_then(serde_json::Value::as_str)
        });
    match target {
        Some(target) => format!("{} {}", call.name, normalize(target)),
        None => format!("{} {}", call.name, call.arguments),
    }
}

/// How many times in a row the agent made this call.
fn repeats(run: &mut TaskRun, key: String) -> usize {
    let count = match &run.repeated_call {
        Some((last, count)) if *last == key => count + 1,
        _ => 1,
    };
    run.repeated_call = Some((key, count));
    count
}

fn routed_call(name: &str, arguments: serde_json::Value) -> ToolCall {
    ToolCall {
        id: "route".to_owned(),
        name: name.to_owned(),
        arguments,
    }
}

fn failed_to_start(error: DesktopError) -> Report {
    Report {
        status: match error {
            DesktopError::Stopped => TaskStatus::Stopped,
            other => TaskStatus::Failed(other.to_string()),
        },
        summary: String::new(),
        actions: Vec::new(),
        problems: Vec::new(),
    }
}

fn tool_result(call: &ToolCall, content: &str, is_error: bool, prefix: &str) -> ToolResult {
    ToolResult {
        call_id: call.id.clone(),
        name: call.name.clone(),
        content: format!("{prefix}{content}"),
        is_error,
    }
}

fn not_run(call: &ToolCall) -> ToolResult {
    tool_result(call, NOT_RUN, true, "")
}

/// Earlier views are out of date and fill the context: only their first line stays.
fn keep_only_latest_views(transcript: &mut [Entry]) {
    let latest = transcript
        .iter()
        .rposition(|entry| matches!(entry, Entry::ToolResults(_)));
    for (index, entry) in transcript.iter_mut().enumerate() {
        if Some(index) != latest
            && let Entry::ToolResults(results) = entry
        {
            shorten(results);
        }
    }
}

fn drop_all_views(transcript: &mut [Entry]) {
    for entry in transcript {
        if let Entry::ToolResults(results) = entry {
            shorten(results);
        }
    }
}

fn shorten(results: &mut [ToolResult]) {
    for result in results {
        if let Some((first, _)) = result.content.split_once('\n') {
            result.content = first.to_owned();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn results(content: &str) -> Entry {
        Entry::ToolResults(vec![ToolResult {
            call_id: "c".into(),
            name: "read_window".into(),
            content: content.into(),
            is_error: false,
        }])
    }

    #[test]
    fn only_the_latest_view_stays_whole() {
        let mut transcript = vec![
            results("Read a.\n@s1:e1 button"),
            results("Read b.\n@s2:e1 link"),
        ];
        keep_only_latest_views(&mut transcript);
        assert!(matches!(&transcript[0], Entry::ToolResults(r) if r[0].content == "Read a."));
        assert!(matches!(&transcript[1], Entry::ToolResults(r) if r[0].content.contains("@s2:e1")));
    }
}
