use serde::{Deserialize, Serialize};

/// One pill of the overlay, as the overlay and the command line see it. The
/// task text stays in sujad.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SuggestionItem {
    /// Unique among the pills of one tap. `choose` takes it.
    pub id: u32,
    pub label: String,
    pub source: SuggestionSource,
    /// The names of the secrets that the task uses.
    pub secrets: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SuggestionSource {
    Rule,
    Procedure,
    Model,
}

/// Why the overlay closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OverlayClosed {
    Chosen,
    Dismissed,
    /// The user held the hotkey to speak instead.
    Voice,
}
