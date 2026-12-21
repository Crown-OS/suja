//! The desktop as one task sees it: the windows it knows, the latest view of each, and the field
//! it typed into last. Each tool call of the task agent runs here.

mod arguments;
mod elements;
mod generated;
mod launch;
mod presentation;
mod windows;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crownos_ui_elements::{Element, Snapshot};
use serde_json::Value;
use suja_model::ToolCall;

use crate::apps::DesktopApp;
use crate::client::ComputerUse;
use crate::error::DesktopError;
use crate::step::{StepControl, StepOutcome};
use crate::vision::Vision;
use arguments::{bool_argument, str_argument};

pub struct DesktopSession {
    client: Arc<ComputerUse>,
    catalog: crownos_ui_elements::catalog::Catalog,
    generated: Vec<suja_model::ToolSpec>,
    pending_target: Option<(String, String, String)>,
    pub(crate) guide: bool,
    vision: Option<Arc<Vision>>,
    apps: Option<Vec<DesktopApp>>,
    pending_title: Option<String>,
    /// The window that a step without a `window` argument uses.
    current: Option<String>,
    views: HashMap<String, Snapshot>,
    known_windows: HashSet<String>,
    /// The window and the field that text went into last, for Enter and other keys.
    typed_field: Option<(String, Element)>,
    /// The user's windows that went to the agent workspace, where the agent's cursor works.
    moved_windows: Vec<String>,
    private_windows: HashSet<String>,
}

/// A step failed in a way that ends the task.
pub type Fatal = DesktopError;

impl DesktopSession {
    pub fn new(client: Arc<ComputerUse>, vision: Option<Arc<Vision>>, title: String) -> Self {
        Self {
            catalog: client.catalog(),
            generated: Vec::new(),
            pending_target: None,
            guide: false,
            client,
            vision,
            apps: None,
            pending_title: Some(title),
            current: None,
            views: HashMap::new(),
            known_windows: HashSet::new(),
            typed_field: None,
            moved_windows: Vec::new(),
            private_windows: HashSet::new(),
        }
    }

    /// The daemon creates a workspace at begin_task. Planning and reading need none.
    async fn begin_action(&mut self) -> Result<(), DesktopError> {
        if let Some(title) = self.pending_title.take()
            && let Err(error) = self.client.begin_task(&title).await
        {
            self.pending_title = Some(title);
            return Err(error);
        }
        Ok(())
    }

    /// Ends the task with the daemon. The user's windows that went to the agent workspace come
    /// back to the user's screen, so that the user sees the result.
    pub async fn end(&mut self) {
        if self.pending_title.is_some() {
            return;
        }
        for window in self.moved_windows.drain(..) {
            if let Err(error) = self.client.make_visible(&window).await {
                tracing::warn!(%error, window, "cannot bring the window back to the user's screen");
            }
        }
        if let Err(error) = self.client.end_task().await {
            tracing::debug!(%error, "cannot end the desktop task");
        }
    }

    /// Runs one tool call. With `approved`, the user has said yes to it.
    pub async fn execute(&mut self, call: &ToolCall, approved: bool) -> Result<StepOutcome, Fatal> {
        if self.guide && !generated::guidance(&call.name) && !call.name.starts_with("ui_") {
            return Ok(StepOutcome::failed(
                "Guidance only. Locate the control and leave it unchanged.",
            ));
        }
        let arguments = &call.arguments;
        let outcome = match call.name.as_str() {
            name if name.starts_with("ui_") => self.generated_call(call, approved).await,
            "list_windows" => self.list_windows().await,
            "open_app" => {
                self.open_app(
                    str_argument(arguments, "name"),
                    bool_argument(arguments, "private").unwrap_or(true),
                )
                .await
            }
            "present_window" => {
                self.present(str_argument(arguments, "window").unwrap_or_default())
                    .await
            }
            "focus_window" => self.focus_window(str_argument(arguments, "window")).await,
            "read_image_text" | "watch_window" => {
                self.visual_read(
                    str_argument(arguments, "window"),
                    call.name == "watch_window",
                )
                .await
            }
            "read_window" => {
                self.read_window(
                    str_argument(arguments, "window"),
                    str_argument(arguments, "filter"),
                )
                .await
            }
            "look" => {
                self.look(
                    str_argument(arguments, "window"),
                    str_argument(arguments, "question").unwrap_or("What does the window show?"),
                )
                .await
            }
            "click" => self.click(arguments, approved).await,
            "type_text" => self.type_text(arguments, approved).await,
            "press_keys" => self.press_keys(arguments, approved).await,
            "scroll" => self.scroll(arguments).await,
            "open_url" => {
                self.open_url(
                    str_argument(arguments, "url").unwrap_or_default(),
                    str_argument(arguments, "browser") != Some("user"),
                )
                .await
            }
            "type_secret" => self.type_secret(arguments).await,
            "ask_user" => Ok(ask_user(arguments, approved)),
            "done" => Ok(done(arguments)),
            other => Ok(StepOutcome::failed(format!(
                "There is no tool called {other}."
            ))),
        };
        match outcome {
            Err(
                fatal @ (DesktopError::Stopped
                | DesktopError::Interrupted
                | DesktopError::Unavailable(_)),
            ) => Err(fatal),
            Err(error) => Ok(StepOutcome::failed(error.to_string())),
            Ok(outcome) => Ok(outcome),
        }
    }
}

fn ask_user(arguments: &Value, approved: bool) -> StepOutcome {
    let question = str_argument(arguments, "question").unwrap_or("Should I go on?");
    if approved {
        StepOutcome::looked("The user said yes.", String::new())
    } else {
        StepOutcome::needs_consent(question)
    }
}

fn done(arguments: &Value) -> StepOutcome {
    let summary = str_argument(arguments, "summary")
        .unwrap_or_default()
        .to_owned();
    let completed = bool_argument(arguments, "completed").unwrap_or(false);
    StepOutcome {
        control: StepControl::Done {
            completed,
            summary: summary.clone(),
        },
        ..StepOutcome::looked(summary, String::new())
    }
}
