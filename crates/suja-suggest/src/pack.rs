//! What suja knows about the screen when the user taps the hotkey. The visual
//! context engine fills it through `context_pack`. Without the engine, sujad
//! fills the focus and the selection only.
//!
//! Every text in the pack is redacted before it gets here. Secret values never
//! come into the pack: an environment variable has a name and a state only.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ContextPack {
    pub focus: Option<Focus>,
    /// The newest text lines of the focused window, redacted.
    pub screen_lines: Vec<String>,
    /// The variables of the focused environment file, by name.
    pub env_variables: Vec<EnvVariable>,
    pub screen_states: Vec<ScreenState>,
    /// Action symbols of the last minutes, oldest first, such as `focus(code)`.
    pub recent_actions: Vec<String>,
    /// The next actions that the engine expects, most likely first.
    pub predicted_next: Vec<PredictedAction>,
    /// What the engine learned from earlier picks, by suggestion kind.
    pub preference_hints: Vec<PreferenceHint>,
    /// The engine's key of the project, such as its root folder. Feedback
    /// goes back with it.
    pub project_key: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PreferenceHint {
    /// A suggestion kind, such as `env_file.fill_from_secrets` or
    /// `run_in_terminal(git push)`.
    pub kind: String,
    /// From 0 to 1: above 0.5 the user tends to pick it here.
    pub mean: f32,
    /// The user dismissed it here not long ago.
    pub hidden: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct Focus {
    pub app_id: String,
    pub title: String,
    /// The file or page name, such as `.env`.
    pub document: Option<String>,
    pub project: Option<String>,
    pub url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct EnvVariable {
    pub name: String,
    pub value: ValueState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ValueState {
    Empty,
    Set,
}

/// What the screen shows, from the engine's screen-state rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ScreenState {
    CommandFailed,
    BuildFailed,
    MergeConflict,
    PullRequest,
    #[serde(other)]
    Other,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PredictedAction {
    /// An action symbol, such as `visit(github.com)`.
    pub action: String,
    /// The calibrated probability, from 0 to 1.
    pub probability: f32,
}

impl ContextPack {
    pub fn has_state(&self, state: ScreenState) -> bool {
        self.screen_states.contains(&state)
    }

    pub fn app_id(&self) -> &str {
        self.focus
            .as_ref()
            .map_or("", |focus| focus.app_id.as_str())
    }

    pub fn document(&self) -> Option<&str> {
        self.focus.as_ref()?.document.as_deref()
    }
}
