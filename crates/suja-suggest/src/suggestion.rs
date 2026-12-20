use serde::{Deserialize, Serialize};

/// One pill of the overlay, and the task that the agent gets when the user
/// picks it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Suggestion {
    /// The pill text, at most [`crate::MAX_LABEL_CHARS`] characters.
    pub label: String,
    /// The full instruction for the agent.
    pub task: String,
    /// The names of the secrets that the task uses. The values stay in the
    /// secrets manager.
    pub secrets: Vec<String>,
    pub source: Source,
    /// What the suggestion does, the same for each screen where it shows,
    /// such as `env_file.fill_from_secrets`. Preferences are kept by kind.
    pub kind: String,
    /// The rank before preferences, from 0 to 1.
    pub score: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Source {
    Rule,
    Procedure,
    Model,
}

impl Suggestion {
    pub fn is_read_only(&self) -> bool {
        self.source == Source::Rule
            && matches!(
                self.kind.as_str(),
                "browser.summarize"
                    | "browser.review_pull_request"
                    | "editor.explain"
                    | "terminal.explain"
            )
    }
}
