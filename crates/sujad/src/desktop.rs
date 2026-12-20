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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SuggestionMode {
    Desktop,
    ReadOnly,
    Disabled,
}

/// Register desktop controls only when the executor can use them.
pub fn register(
    registry: &mut Registry,
    config: &Config,
    base: &Arc<dyn ChatModel>,
    experts: &[Expert],
    progress: mpsc::UnboundedSender<Progress>,
) -> SuggestionMode {
    if !config.desktop.enabled {
        return SuggestionMode::Disabled;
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
    if !executor.accepts_tools() {
        tracing::info!("The desktop executor cannot call Suja tools");
        return if base.accepts_tools() {
            SuggestionMode::Disabled
        } else {
            SuggestionMode::ReadOnly
        };
    }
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
    SuggestionMode::Desktop
}

#[cfg(test)]
mod tests {
    use super::*;
    use suja_router::{BackendConfig, ModelConfig, load_models};

    #[tokio::test]
    async fn cli_providers_do_not_register_desktop_control() -> anyhow::Result<()> {
        for base in [
            BackendConfig::Codex(Default::default()),
            BackendConfig::ClaudeCode(Default::default()),
        ] {
            let models = load_models(&ModelConfig {
                base,
                ..ModelConfig::default()
            })
            .await?;
            let mut registry = Registry::default();
            let (progress, _) = mpsc::unbounded_channel();
            let mode = register(
                &mut registry,
                &Config::default(),
                &models.base,
                &[],
                progress,
            );
            assert_eq!(mode, SuggestionMode::ReadOnly);
            assert!(
                !registry
                    .names()
                    .any(|name| name == suja_desktop::DESKTOP_TASK_TOOL)
            );
        }
        Ok(())
    }
}
