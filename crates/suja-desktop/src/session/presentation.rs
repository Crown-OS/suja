use std::time::Duration;
use tokio::time::{Instant, sleep};

use super::DesktopSession;
use crate::{DesktopError, step::StepOutcome};

impl DesktopSession {
    pub(super) async fn present(&mut self, id: &str) -> Result<StepOutcome, DesktopError> {
        if !self.private_windows.contains(id) {
            return Ok(StepOutcome::failed(
                "Only present a window opened privately in this task.",
            ));
        }
        let window = self.resolve_window(Some(id)).await?;
        if window.identifier != id || !window.state.agent_workspace {
            return Ok(StepOutcome::failed(
                "The private window changed. Check the list again.",
            ));
        }
        self.client.make_visible(id).await?;
        self.views.remove(id);
        self.typed_field = None;
        self.generated.clear();
        let end = Instant::now() + Duration::from_secs(2);
        loop {
            if self
                .windows()
                .await?
                .iter()
                .any(|w| w.identifier == id && !w.state.agent_workspace && !w.output.is_empty())
            {
                self.private_windows.remove(id);
                return Ok(StepOutcome::changed(
                    "Moved the result to the user's workspace.",
                    "",
                ));
            }
            if Instant::now() >= end {
                return Ok(StepOutcome::failed(
                    "Presentation requested but placement is unknown. Check list_windows.",
                ));
            }
            sleep(Duration::from_millis(45)).await;
        }
    }
}
