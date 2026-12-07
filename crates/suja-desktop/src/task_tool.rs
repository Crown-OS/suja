//! `desktop_task`: the one tool that the voice model calls to operate the desktop.

use std::sync::Arc;

use async_trait::async_trait;
use serde_json::{Value, json};
use suja_tools::{Tool, ToolError, ToolOutcome, ToolSpec, argument_str};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

use crate::task::{DesktopAgent, TaskEnd, WaitingTask};

pub const DESKTOP_TASK_TOOL: &str = "desktop_task";

pub struct DesktopTaskTool {
    agent: Arc<DesktopAgent>,
    waiting: Mutex<Option<Box<WaitingTask>>>,
}

impl DesktopTaskTool {
    pub fn new(agent: Arc<DesktopAgent>) -> Self {
        Self {
            agent,
            waiting: Mutex::new(None),
        }
    }
}

#[async_trait]
impl Tool for DesktopTaskTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: DESKTOP_TASK_TOOL,
            description: "Operate the user's desktop: open and switch apps and windows, open websites in the user's browser, read what is on screen, click, type, use keyboard shortcuts, scroll, and change settings in apps. Give the user's whole request as the task, with every detail they said. It returns what was done and what was not. Not for reading or finding files (read_file, search_files), volume or brightness (adjust_setting), or media playback (media_control).",
            parameters: json!({
                "type": "object",
                "properties": {
                    "task": {"type": "string", "description": "The request in the user's words, for example: open Settings and change the wallpaper"}
                },
                "required": ["task"]
            }),
        }
    }

    async fn call(&self, arguments: Value) -> Result<ToolOutcome, ToolError> {
        self.run(arguments, false, CancellationToken::new()).await
    }

    async fn call_confirmed(&self, arguments: Value) -> Result<ToolOutcome, ToolError> {
        self.run(arguments, true, CancellationToken::new()).await
    }

    async fn run(
        &self,
        arguments: Value,
        confirmed: bool,
        cancel: CancellationToken,
    ) -> Result<ToolOutcome, ToolError> {
        let mut waiting = self.waiting.lock().await;
        let end = match (confirmed, waiting.take()) {
            (true, Some(task)) => self.agent.resume(*task, cancel).await,
            (true, None) => {
                return Ok(ToolOutcome::failure("no desktop step waits for a yes"));
            }
            (false, earlier) => {
                if let Some(task) = earlier {
                    self.agent.abandon(*task).await;
                }
                let task = argument_str(&arguments, "task")?;
                self.agent.start(task, cancel).await
            }
        };
        Ok(match end {
            TaskEnd::Finished(report) => report.outcome(),
            TaskEnd::Waiting { question, task } => {
                *waiting = Some(task);
                ToolOutcome::needs_confirmation(question)
            }
        })
    }
}
