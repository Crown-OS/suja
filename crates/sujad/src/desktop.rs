//! Desktop tasks: the `desktop_task` tool and its task agent.

use std::sync::Arc;
use std::time::Duration;

use suja_desktop::{ComputerUse, DesktopAgent, DesktopLimits, DesktopTaskTool, Progress, Vision};
use suja_model::{ChatModel, Expert};
use suja_tools::Registry;
use tokio::sync::mpsc;

use crate::config::Config;

/// The name that the agent workspace, its cursor and the audit log show.
const AGENT_NAME: &str = "Suja";

/// Adds `desktop_task` to the registry, unless desktop tasks are off.
pub fn register(
    registry: &mut Registry,
    config: &Config,
    base: &Arc<dyn ChatModel>,
    experts: &[Expert],
    progress: mpsc::UnboundedSender<Progress>,
) {
    if !config.desktop.enabled {
        return;
    }
    let executor = match &config.desktop.executor {
        None => base.clone(),
        Some(name) => match experts.iter().find(|expert| &expert.name == name) {
            Some(expert) => expert.model.clone(),
            None => {
                tracing::warn!(expert = %name, "the desktop executor is not a loaded expert; the base model drives tasks");
                base.clone()
            }
        },
    };
    let vision =
        config
            .vision()
            .and_then(|vision| match Vision::new(&vision.base_url, vision.model) {
                Ok(vision) => Some(Arc::new(vision)),
                Err(error) => {
                    tracing::info!(%error, "desktop tasks have no screenshot model");
                    None
                }
            });
    tracing::info!(
        executor = config.desktop.executor.as_deref().unwrap_or("base"),
        vision = vision.is_some(),
        "desktop tasks ready"
    );
    let agent = DesktopAgent::new(
        executor,
        Arc::new(ComputerUse::new(AGENT_NAME)),
        vision,
        DesktopLimits {
            max_steps: config.desktop.max_steps,
            time_limit: Duration::from_secs(config.desktop.time_limit_seconds),
        },
        Some(progress),
    );
    registry.register(DesktopTaskTool::new(Arc::new(agent)));
}
