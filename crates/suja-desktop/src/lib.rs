//! Desktop tasks for suja. The voice model hands a request to `desktop_task`; a task agent then
//! opens, reads and operates windows through crownos-computer-use, as the agent "Suja". A task
//! is routed, planned, run and checked (see `task`). The user
//! keeps control: the agent workspace's takeover pauses it, Stop ends it, and actions that send,
//! buy, delete or change security settings wait for the user's yes.

mod apps;
mod check;
mod client;
mod error;
mod guard;
mod plan;
mod prompt;
mod report;
mod route;
mod session;
mod step;
mod task;
mod task_tool;
mod tool_specs;
mod utils;
mod view;
mod vision;

pub use client::ComputerUse;
pub use error::DesktopError;
pub use report::{Report, TaskStatus};
pub use task::{DesktopAgent, DesktopLimits, Progress, TaskEnd};
pub use task_tool::{DESKTOP_TASK_TOOL, DesktopTaskTool};
pub use vision::Vision;
