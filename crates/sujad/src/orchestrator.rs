use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use anyhow::{Result, bail};
use suja_agent::{Agent, AgentError, TurnEvent, TurnReport};
use suja_desktop::{DESKTOP_TASK_TOOL, Progress};
use suja_model::{AudioInput, ToolCall};
use suja_proto::AssistantState;
use suja_proto::protocol::{self, Event};
use suja_speech::SentenceChunker;
use tokio::sync::{mpsc, watch};
use tokio_util::sync::CancellationToken;

use crate::audio::capture::{CaptureEvent, ListenHandle, SpeechEvent};
use crate::desktop::SuggestionMode;
use crate::hold::{HoldAction, HoldTracker, PressId};
use crate::hotkey::HotkeyEvent;
use crate::ipc::Request;
use crate::overlay::{Outcome, Output, OverlaySession, Update};
use crate::suggest::{Prepared, Suggester};
use crate::tts_thread::{TtsEvent, TtsHandle};
use crate::turn::TurnClock;

type TurnEventSink = Box<dyn FnMut(TurnEvent) + Send>;

pub struct Inputs {
    pub requests: mpsc::UnboundedReceiver<Request>,
    pub hotkeys: mpsc::UnboundedReceiver<HotkeyEvent>,
    pub speech: mpsc::UnboundedReceiver<CaptureEvent>,
    pub tts: mpsc::UnboundedReceiver<TtsEvent>,
    pub desktop: mpsc::UnboundedReceiver<Progress>,
}

pub struct Outputs {
    pub events: mpsc::UnboundedSender<Event>,
    pub state: watch::Sender<AssistantState>,
    pub context_tokens: Arc<AtomicU32>,
}

pub struct Services {
    pub volume: Option<(String, Arc<tokio::sync::Mutex<suja_volume::Executor>>)>,
    pub focused_terminal: bool,
    pub tap_terminal: bool,
    pub agent: Arc<Agent>,
    pub context: Option<Arc<suja_context::Collector>>,
    pub suggester: Option<Arc<Suggester>>,
    pub suggestion_mode: SuggestionMode,
    pub listen: ListenHandle,
    pub tts: TtsHandle,
    pub tts_events: mpsc::UnboundedSender<TtsEvent>,
    pub idle_reset: Duration,
}

struct ActiveTurn {
    id: u64,
    cancel: CancellationToken,
    clock: TurnClock,
    chunker: SentenceChunker,
    llm_done: bool,
    tts_pending: usize,
    spoke: bool,
}

pub struct Orchestrator {
    inputs: Inputs,
    outputs: Outputs,
    services: Services,
    state: AssistantState,
    next_turn: u64,
    next_recording: u64,
    recording: Option<u64>,
    turn: Option<ActiveTurn>,
    turn_events: mpsc::UnboundedSender<(u64, TurnEvent)>,
    turn_inbox: mpsc::UnboundedReceiver<(u64, TurnEvent)>,
    last_activity: tokio::time::Instant,
    release_at: Option<tokio::time::Instant>,
    hold: HoldTracker,
    /// Whether the microphone is open because the hotkey is held, and not
    /// because of a `talk` request.
    hold_listening: bool,
    recording_due_sender: mpsc::UnboundedSender<PressId>,
    recording_due: mpsc::UnboundedReceiver<PressId>,
    overlay: OverlaySession,
    suggestion_sender: mpsc::UnboundedSender<(u64, Update)>,
    suggestion_inbox: mpsc::UnboundedReceiver<(u64, Update)>,
}

impl Orchestrator {
    pub fn new(inputs: Inputs, outputs: Outputs, services: Services) -> Self {
        let (turn_events, turn_inbox) = mpsc::unbounded_channel();
        let (recording_due_sender, recording_due) = mpsc::unbounded_channel();
        let (suggestion_sender, suggestion_inbox) = mpsc::unbounded_channel();
        Self {
            inputs,
            outputs,
            services,
            state: AssistantState::Idle,
            next_turn: 1,
            next_recording: 1,
            recording: None,
            turn: None,
            turn_events,
            turn_inbox,
            last_activity: tokio::time::Instant::now(),
            release_at: None,
            hold: HoldTracker::default(),
            hold_listening: false,
            recording_due_sender,
            recording_due,
            overlay: OverlaySession::default(),
            suggestion_sender,
            suggestion_inbox,
        }
    }

    pub async fn run(mut self) -> Result<()> {
        let mut idle_tick = tokio::time::interval(Duration::from_secs(5));
        loop {
            tokio::select! {
                Some(request) = self.inputs.requests.recv() => self.on_request(request).await,
                Some(key) = self.inputs.hotkeys.recv() => self.on_hotkey(key)?,
                Some(press) = self.recording_due.recv() => {
                    if let Some(action) = self.hold.recording_due(press) {
                        self.on_hold_action(action);
                    }
                }
                Some((job, update)) = self.suggestion_inbox.recv() => {
                    tracing::debug!(job, pills = ?update.pill_labels(), "suggestions update");
                    if let Some(output) = self.overlay.update(job, update) {
                        self.emit_overlay(output);
                    }
                }
                Some(event) = self.inputs.speech.recv() => self.on_speech(event),
                Some(event) = self.inputs.tts.recv() => self.on_tts(event),
                Some(progress) = self.inputs.desktop.recv() => self.on_desktop_progress(progress),
                Some((turn_id, event)) = self.turn_inbox.recv() => self.on_turn_event(turn_id, event),
                _ = idle_tick.tick() => self.on_idle_tick().await,
                _ = tokio::signal::ctrl_c() => return Ok(()),
            }
        }
    }

    fn set_state(&mut self, state: AssistantState) {
        if self.state == state {
            return;
        }
        tracing::debug!(from = ?self.state, to = ?state, "state");
        self.state = state.clone();
        let _ = self.outputs.state.send(state.clone());
        self.emit(Event::StateChanged(protocol::StateChanged { state }));
    }

    fn emit(&self, event: Event) {
        let _ = self.outputs.events.send(event);
    }

    async fn on_request(&mut self, request: Request) {
        tracing::debug!(?request, "request");
        match request {
            Request::TalkStart => self.start_listening(),
            Request::TalkStop => self.stop_listening(),
            Request::TalkToggle => {
                if self.state == AssistantState::Listening {
                    self.stop_listening();
                } else {
                    self.start_listening();
                }
            }
            Request::Cancel => self.cancel_turn(),
            Request::Say(text) => self.say(text),
            Request::Ask(text) => {
                self.cancel_turn();
                self.release_at = Some(tokio::time::Instant::now());
                self.emit(Event::FinalTranscript(protocol::FinalTranscript {
                    text: text.clone(),
                }));
                self.run_turn(text, None);
            }
            Request::Suggest => self.start_suggestions(true),
            Request::Tap => {
                if !self.overlay.is_shown() {
                    self.start_suggestions(false);
                }
                self.on_hold_action(HoldAction::Tap);
            }
            Request::Choose(id) => {
                if let Some((pill, outcome)) = self.overlay.choose(id) {
                    self.emit_overlay(Output::Hide(suja_proto::OverlayClosed::Chosen));
                    self.learn(&outcome);
                    if crate::suggest::requests_access(&pill) {
                        if let Some(context) = &self.services.context
                            && let Err(error) = context.request_window_access()
                        {
                            self.emit(Event::Failure(protocol::Failure {
                                message: error.to_string(),
                            }));
                        }
                    } else {
                        self.start_task(pill, outcome.pack.focus.as_ref());
                    }
                }
            }
            Request::Dismiss => {
                if let Some(outcome) = self.overlay.dismiss() {
                    self.emit_overlay(Output::Hide(suja_proto::OverlayClosed::Dismissed));
                    self.learn(&outcome);
                }
            }
        }
    }

    /// Starts the pills of a press. They show only after a tap, or at once
    /// when `announce` is set for the command line.
    fn start_suggestions(&mut self, announce: bool) {
        let Some(suggester) = self.services.suggester.clone() else {
            return;
        };
        let (job, cancel) = self.overlay.begin(announce);
        tracing::debug!(job, announce, "suggestions started");

        let updates = self.suggestion_sender.clone();
        tokio::spawn(async move {
            let draft = match suggester.prepare().await {
                Prepared::Fullscreen => {
                    let _ = updates.send((job, Update::Fullscreen));
                    return;
                }
                Prepared::Ready(draft) => draft,
            };
            let done = suggester.is_final(&draft);
            let _ = updates.send((
                job,
                Update::Draft {
                    pack: Box::new(draft.pack.clone()),
                    pills: draft.pills.clone(),
                    done,
                },
            ));
            if done {
                return;
            }
            tokio::select! {
                pills = suggester.refine(draft, cancel.clone()) => {
                    let _ = updates.send((job, Update::Refined(pills)));
                }
                () = cancel.cancelled() => {}
            }
        });
    }

    fn emit_overlay(&self, output: Output) {
        tracing::debug!(?output, "overlay");
        match output {
            Output::Show { items, loading } => {
                self.emit(Event::OverlayShow(protocol::OverlayShow {}));
                self.emit(Event::Suggestions(protocol::Suggestions { items, loading }));
            }
            Output::Pills { items, loading } => {
                self.emit(Event::Suggestions(protocol::Suggestions { items, loading }));
            }
            Output::Hide(reason) => self.emit(Event::OverlayHide(protocol::OverlayHide { reason })),
        }
    }

    fn learn(&self, outcome: &Outcome) {
        tracing::debug!(shown = outcome.shown.len(), chosen = ?outcome.chosen, "suggestion feedback");
        if let Some(suggester) = &self.services.suggester {
            suggester.feedback(&outcome.pack, &outcome.shown, outcome.chosen);
        }
    }

    fn start_task(&mut self, pill: suja_suggest::Suggestion, focus: Option<&suja_suggest::Focus>) {
        tracing::info!(label = %pill.label, kind = %pill.kind, secrets = ?pill.secrets, "task chosen");
        tracing::debug!(task = ?pill.task, "task of the chosen pill");
        self.cancel_turn();
        self.release_at = Some(tokio::time::Instant::now());
        self.emit(Event::FinalTranscript(protocol::FinalTranscript {
            text: pill.label.clone(),
        }));
        match self.services.suggestion_mode {
            SuggestionMode::ReadOnly if pill.is_read_only() => {
                let screen = focus.map(|window| {
                    format!("focused app={:?} title={:?}", window.app_id, window.title)
                });
                self.spawn_turn(move |agent, cancel, on_event, inference| async move {
                    let _ = inference.set(std::time::Instant::now());
                    agent
                        .turn(&pill.task, screen.as_deref(), cancel, on_event)
                        .await
                });
                return;
            }
            SuggestionMode::ReadOnly | SuggestionMode::Disabled => {
                self.say("This suggestion needs desktop controls. Check the Suja model and desktop settings.".into());
                return;
            }
            SuggestionMode::Desktop => {}
        }
        let request = format!("I chose the suggestion \"{}\".", pill.label);
        let call = ToolCall {
            id: format!("suggestion-{}", self.next_turn),
            name: DESKTOP_TASK_TOOL.to_owned(),
            arguments: serde_json::json!({ "task": pill.task }),
        };
        self.spawn_turn(move |agent, cancel, on_event, inference| async move {
            let _ = inference.set(std::time::Instant::now());
            agent.run_chosen(&request, call, cancel, on_event).await
        });
    }

    fn on_hotkey(&mut self, event: HotkeyEvent) -> Result<()> {
        tracing::debug!(?event, "hotkey");
        let now = std::time::Instant::now();
        let actions = match event {
            HotkeyEvent::Assigned(keys) => {
                tracing::info!(keys, "the compositor assigned the hotkey");
                return Ok(());
            }
            HotkeyEvent::Pressed => {
                if !self.overlay.is_shown() {
                    self.start_suggestions(false);
                }
                self.hold.pressed(now)
            }
            HotkeyEvent::Released => self.hold.released(now).into_iter().collect(),
            HotkeyEvent::Cancelled => {
                if !self.overlay.is_shown() {
                    self.overlay.cancel_work();
                }
                self.hold.cancelled().into_iter().collect()
            }
            HotkeyEvent::Lost(reason) => bail!("lost the connection to the compositor: {reason}"),
        };
        for action in actions {
            self.on_hold_action(action);
        }
        Ok(())
    }

    fn on_hold_action(&mut self, action: HoldAction) {
        tracing::debug!(?action, "hold action");
        match action {
            HoldAction::ScheduleRecording { press, at } => {
                let due = self.recording_due_sender.clone();
                tokio::spawn(async move {
                    tokio::time::sleep_until(at.into()).await;
                    let _ = due.send(press);
                });
            }
            HoldAction::Tap => {
                if self.services.tap_terminal && self.state == AssistantState::Idle {
                    self.read_terminal();
                    return;
                }
                self.emit(Event::HotkeyTapped(protocol::HotkeyTapped {}));
                if !self.overlay.is_shown()
                    && self
                        .services
                        .suggester
                        .as_ref()
                        .is_none_or(|suggester| suggester.fullscreen_focused())
                {
                    self.overlay.cancel_work();
                    return;
                }
                if let Some((output, outcome)) = self.overlay.tap() {
                    self.emit_overlay(output);
                    if let Some(outcome) = outcome {
                        self.learn(&outcome);
                    }
                }
            }
            HoldAction::Abandon => {
                if !self.overlay.is_shown() {
                    self.overlay.cancel_work();
                }
            }
            HoldAction::StartRecording => {
                if let Some(output) = self.overlay.hold() {
                    self.emit_overlay(output);
                }
                if self.state != AssistantState::Listening {
                    self.start_listening();
                    self.hold_listening = true;
                }
            }
            HoldAction::SendRecording => {
                if self.take_hold_listening() {
                    self.stop_listening();
                }
            }
            HoldAction::DropRecording => {
                if self.take_hold_listening() {
                    self.cancel_turn();
                }
            }
        }
    }

    /// Whether the open microphone belongs to the hotkey hold, which then
    /// gives it up.
    fn take_hold_listening(&mut self) -> bool {
        std::mem::take(&mut self.hold_listening) && self.state == AssistantState::Listening
    }

    fn start_listening(&mut self) {
        self.hold_listening = false;
        self.cancel_turn();
        self.last_activity = tokio::time::Instant::now();
        let recording = self.next_recording;
        self.next_recording += 1;
        self.recording = Some(recording);
        tracing::debug!(recording, "microphone opened");
        self.services.listen.start(recording);
        self.set_state(AssistantState::Listening);
    }

    fn stop_listening(&mut self) {
        if self.state == AssistantState::Listening {
            self.release_at = Some(tokio::time::Instant::now());
            tracing::debug!(recording = ?self.recording, "microphone closed, waiting for the transcript");
            self.services.listen.stop();
            self.set_state(AssistantState::Thinking);
        }
    }

    fn cancel_turn(&mut self) {
        if let Some(recording) = self.recording.take() {
            tracing::debug!(recording, "recording dropped");
            self.services.listen.discard();
        }
        self.release_at = None;
        if let Some(turn) = self.turn.take() {
            tracing::debug!(turn = turn.id, "turn cancelled");
            turn.cancel.cancel();
            self.services.tts.set_current_turn(0);
        }
        self.set_state(AssistantState::Idle);
    }

    fn say(&mut self, text: String) {
        self.cancel_turn();
        let turn_id = self.begin_turn();
        let chunks = self
            .with_turn(turn_id, |turn| {
                turn.llm_done = true;
                let mut chunks = turn.chunker.push(&text);
                chunks.extend(turn.chunker.flush());
                chunks
            })
            .unwrap_or_default();
        self.set_state(AssistantState::Speaking);
        self.speak_chunks(turn_id, chunks);
        self.finish_if_done();
    }

    fn begin_turn(&mut self) -> u64 {
        let id = self.next_turn;
        self.next_turn += 1;
        let cancel = CancellationToken::new();
        self.services.tts.set_current_turn(id);
        let started = self
            .release_at
            .take()
            .unwrap_or_else(tokio::time::Instant::now);
        self.turn = Some(ActiveTurn {
            id,
            cancel,
            clock: TurnClock::start_at(id, started.into_std()),
            chunker: SentenceChunker::default(),
            llm_done: false,
            tts_pending: 0,
            spoke: false,
        });
        id
    }

    fn on_speech(&mut self, CaptureEvent { recording, event }: CaptureEvent) {
        if self.recording != Some(recording) {
            tracing::debug!(recording, current = ?self.recording, "speech of an old recording ignored");
            return;
        }
        match event {
            SpeechEvent::Level(level) => self.emit(Event::MicLevel(protocol::MicLevel { level })),
            SpeechEvent::Partial(text) => {
                tracing::debug!(recording, %text, "partial transcript");
                self.emit(Event::PartialTranscript(protocol::PartialTranscript {
                    text,
                }))
            }
            SpeechEvent::Final { text, audio } => {
                self.recording = None;
                let text = text.trim().to_lowercase();
                tracing::debug!(
                    recording,
                    %text,
                    audio_seconds = audio
                        .as_ref()
                        .map(|audio| audio.samples.len() as f32 / audio.sample_rate.max(1) as f32),
                    "final transcript"
                );
                self.emit(Event::FinalTranscript(protocol::FinalTranscript {
                    text: text.clone(),
                }));
                if text.is_empty() {
                    self.release_at = None;
                    self.set_state(AssistantState::Idle);
                } else {
                    self.run_turn(text, audio);
                }
            }
            SpeechEvent::Failed(message) => {
                tracing::debug!(recording, %message, "speech failed");
                self.emit(Event::Failure(protocol::Failure { message }));
                self.cancel_turn();
            }
        }
    }

    fn read_terminal(&mut self) {
        self.spawn_turn(move |_, cancel, mut emit, _| async move {
            let spoken = tokio::select! {
                biased;
                () = cancel.cancelled() => return Ok(TurnReport::default()),
                answer = suja_context::focused::answer() => answer,
            };
            emit(TurnEvent::Text(spoken));
            emit(TurnEvent::Finished(suja_model::FinishReason::EndOfTurn));
            Ok(TurnReport::default())
        });
    }

    fn run_turn(&mut self, text: String, audio: Option<AudioInput>) {
        if self.services.context.is_none()
            && let Some(intent) = suja_volume::intent(&text)
        {
            let Some((grant, executor)) = self.services.volume.clone() else {
                self.say("Volume changes are off.".into());
                return;
            };
            if intent == suja_volume::Intent::Unsupported {
                self.say("Say set volume to a number from zero to one hundred percent.".into());
                return;
            }
            self.spawn_turn(move |_, cancel, mut emit, _| async move {
                let reply = match executor.try_lock() {
                    Ok(mut controller) => controller.run(&grant, intent, cancel).await,
                    Err(_) => "A volume change is already in progress.".into(),
                };
                emit(TurnEvent::Text(reply));
                emit(TurnEvent::Finished(suja_model::FinishReason::EndOfTurn));
                Ok(TurnReport::default())
            });
            return;
        }
        if self.services.context.is_none() && suja_context::focused::requested(&text) {
            if self.services.focused_terminal {
                self.read_terminal();
            } else {
                self.say("Focused terminal access is off.".into());
            }
            return;
        }
        let context = self.services.context.clone();
        tracing::debug!(%text, audio = audio.is_some(), "voice turn");
        self.spawn_turn(move |agent, cancel, on_event, inference| async move {
            let screen = match context {
                Some(collector) => collector.snapshot().await.render(),
                None => None,
            };
            tracing::debug!(
                screen_chars = screen.as_deref().map_or(0, |screen| screen.chars().count()),
                "screen context"
            );
            let _ = inference.set(std::time::Instant::now());
            agent
                .turn_with_audio(&text, screen.as_deref(), audio, cancel, on_event)
                .await
        });
    }

    /// Starts a turn and runs `run` for it in the background.
    fn spawn_turn<Run, Running>(&mut self, run: Run)
    where
        Run: FnOnce(
                Arc<Agent>,
                CancellationToken,
                TurnEventSink,
                Arc<std::sync::OnceLock<std::time::Instant>>,
            ) -> Running
            + Send
            + 'static,
        Running: Future<Output = Result<TurnReport, AgentError>> + Send + 'static,
    {
        let turn_id = self.begin_turn();
        let Some(turn) = self.turn.as_mut() else {
            return;
        };
        tracing::debug!(turn = turn_id, "turn started");
        let inference = turn.clock.inference.clone();
        let cancel = turn.cancel.clone();
        let agent = self.services.agent.clone();
        let events = self.turn_events.clone();
        self.set_state(AssistantState::Thinking);
        tokio::spawn(async move {
            let sink = events.clone();
            let on_event: TurnEventSink = Box::new(move |event| {
                let _ = sink.send((turn_id, event));
            });
            if let Err(error) = run(agent, cancel, on_event, inference).await {
                tracing::error!(%error, turn_id, "turn failed");
                let _ = events.send((
                    turn_id,
                    TurnEvent::Text(format!("Sorry, that failed: {error}")),
                ));
                let _ = events.send((
                    turn_id,
                    TurnEvent::Finished(suja_model::FinishReason::Cancelled),
                ));
            }
        });
    }

    /// Shows each step of a desktop task while the turn waits for it.
    fn on_desktop_progress(&mut self, progress: Progress) {
        tracing::debug!(?progress, "desktop progress");
        match progress {
            Progress::Started { tool, arguments } => {
                if self.turn.is_some() {
                    self.set_state(AssistantState::Tool {
                        name: format!("desktop: {tool}"),
                    });
                }
                self.emit(Event::ToolCall(protocol::ToolCall {
                    name: format!("desktop.{tool}"),
                    arguments,
                }));
            }
            Progress::Finished { tool, ok, summary } => {
                self.emit(Event::ToolResult(protocol::ToolResult {
                    name: format!("desktop.{tool}"),
                    ok,
                    summary,
                }));
            }
            Progress::Plan { steps } => {
                self.emit(Event::ToolResult(protocol::ToolResult {
                    name: "desktop.plan".to_owned(),
                    ok: true,
                    summary: steps.join("; "),
                }));
            }
            Progress::Checked { complete, detail } => {
                self.emit(Event::ToolResult(protocol::ToolResult {
                    name: "desktop.check".to_owned(),
                    ok: complete,
                    summary: detail,
                }));
            }
        }
    }

    fn with_turn<R>(
        &mut self,
        turn_id: u64,
        apply: impl FnOnce(&mut ActiveTurn) -> R,
    ) -> Option<R> {
        self.turn.as_mut().filter(|t| t.id == turn_id).map(apply)
    }

    fn on_turn_event(&mut self, turn_id: u64, event: TurnEvent) {
        if self.turn.as_ref().is_none_or(|t| t.id != turn_id) {
            tracing::debug!(turn = turn_id, "event of an old turn ignored");
            return;
        }
        if !matches!(event, TurnEvent::Text(_)) {
            tracing::debug!(turn = turn_id, ?event, "turn event");
        }
        match event {
            TurnEvent::Text(delta) => {
                let chunks = self.with_turn(turn_id, |turn| {
                    turn.clock.mark_first_token();
                    turn.chunker.push(&delta)
                });
                if delta.is_empty() {
                    return;
                }
                self.emit(Event::AssistantText(protocol::AssistantText { delta }));
                self.speak_chunks(turn_id, chunks.unwrap_or_default());
            }
            TurnEvent::ToolCall(call) => {
                let rest = self
                    .with_turn(turn_id, |turn| turn.chunker.flush())
                    .flatten();
                self.speak_chunks(turn_id, rest.into_iter().collect());
                self.set_state(AssistantState::Tool {
                    name: call.name.clone(),
                });
                self.emit(Event::ToolCall(protocol::ToolCall {
                    name: call.name,
                    arguments: call.arguments.to_string(),
                }));
            }
            TurnEvent::NeedsConfirmation(_) => self.set_state(AssistantState::Confirming),
            TurnEvent::Handoff { expert, task } => {
                tracing::info!(turn = turn_id, %expert, %task, "handed off");
                self.set_state(AssistantState::Tool {
                    name: format!("asking {expert}"),
                });
            }
            TurnEvent::ToolResult { name, outcome } => {
                self.emit(Event::ToolResult(protocol::ToolResult {
                    name,
                    ok: outcome.ok,
                    summary: outcome.spoken_summary,
                }));
                if self.state != AssistantState::Confirming {
                    self.set_state(AssistantState::Thinking);
                }
            }
            TurnEvent::Finished(_) => {
                self.outputs
                    .context_tokens
                    .store(self.services.agent.context_tokens(), Ordering::Relaxed);
                let rest = self
                    .with_turn(turn_id, |turn| turn.chunker.flush())
                    .flatten();
                self.speak_chunks(turn_id, rest.into_iter().collect());
                self.with_turn(turn_id, |turn| {
                    turn.llm_done = true;
                    turn.clock.mark_llm_done();
                });
                self.finish_if_done();
            }
        }
    }

    fn speak_chunks(&mut self, turn_id: u64, chunks: Vec<String>) {
        if chunks.is_empty() {
            return;
        }
        self.with_turn(turn_id, |turn| {
            turn.clock.mark_first_chunk();
            turn.tts_pending += chunks.len();
        });
        for chunk in chunks {
            if !self.services.tts.speak(turn_id, chunk) {
                self.emit(Event::Failure(protocol::Failure {
                    message: "Speech queue full".into(),
                }));
                self.cancel_turn();
                return;
            }
        }
    }

    fn on_tts(&mut self, event: TtsEvent) {
        tracing::debug!(?event, "speech output");
        match event {
            TtsEvent::FirstAudio { turn_id } => {
                let live = self
                    .with_turn(turn_id, |turn| {
                        turn.spoke = true;
                    })
                    .is_some();
                if live {
                    self.set_state(AssistantState::Speaking);
                }
            }
            TtsEvent::Finished { turn_id } => {
                self.with_turn(turn_id, |turn| {
                    turn.tts_pending = turn.tts_pending.saturating_sub(1)
                });
                self.finish_if_done();
            }
            TtsEvent::PlaybackDrained { turn_id } => {
                if self.turn.as_ref().is_some_and(|t| t.id == turn_id) {
                    self.finish_if_done();
                }
            }
            TtsEvent::Failed { turn_id, message } => {
                if self.turn.as_ref().is_some_and(|turn| turn.id == turn_id) {
                    self.emit(Event::Failure(protocol::Failure { message }));
                    self.cancel_turn();
                }
            }
        }
    }

    fn finish_if_done(&mut self) {
        let done = self
            .turn
            .as_ref()
            .is_some_and(|t| t.llm_done && t.tts_pending == 0);
        if !done {
            return;
        }
        if !self.services.tts.playback_drained() {
            let tts = self.services.tts.clone();
            let events = self.services.tts_events.clone();
            let Some(turn) = self.turn.as_ref() else {
                return;
            };
            let turn_id = turn.id;
            let cancel = turn.cancel.clone();
            tokio::spawn(async move {
                let deadline = tokio::time::Instant::now() + Duration::from_secs(4);
                while !tts.playback_drained() {
                    tokio::select! {
                        () = cancel.cancelled() => return,
                        () = tokio::time::sleep_until(deadline) => {
                            let _ = events.send(TtsEvent::Failed { turn_id, message: "Audio output stalled".into() });
                            return;
                        }
                        () = tokio::time::sleep(Duration::from_millis(20)) => {}
                    }
                }
                let _ = events.send(TtsEvent::PlaybackDrained { turn_id });
            });
            return;
        }
        let Some(mut turn) = self.turn.take() else {
            return;
        };
        turn.clock
            .mark_playback_done(self.services.tts.first_playback(turn.id));
        self.last_activity = tokio::time::Instant::now();
        self.emit(Event::TurnFinished(protocol::TurnFinished {
            timings: turn.clock.timings,
        }));
        tracing::info!(
            turn = turn.id,
            first_token_ms = turn.clock.timings.first_token_ms,
            first_audio_ms = turn.clock.timings.first_audio_ms,
            "turn finished"
        );
        self.set_state(AssistantState::Idle);
    }

    async fn on_idle_tick(&mut self) {
        if self.state == AssistantState::Idle
            && self.last_activity.elapsed() > self.services.idle_reset
        {
            tracing::debug!(idle = ?self.services.idle_reset, "conversation reset after idle time");
            self.services.agent.reset_conversation().await;
            self.last_activity = tokio::time::Instant::now();
        }
    }
}
