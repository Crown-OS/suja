//! The pills that suja shows when the user taps the hotkey. Rules for known
//! screens and the next actions from the context engine make candidates at
//! once. The preferences rank them. The local model can then change the
//! order and add one pill ([`rerank`]).

mod cache;
pub mod eval;
mod pack;
mod preferences;
mod procedures;
mod rank;
pub mod rerank;
mod rules;
mod suggestion;
mod utils;

use std::collections::BTreeSet;
use std::time::Instant;

pub use cache::{SuggestionCache, screen_hash};
pub use pack::{
    ContextPack, EnvVariable, Focus, PredictedAction, PreferenceHint, ScreenState, ValueState,
};
pub use preferences::{Feedback, Preferences, screen_key};
pub use rank::{MIN_SCORE, rank};
pub use rules::app_suggestion;
pub use suggestion::{Source, Suggestion};
pub use utils::document::{document_and_project, is_env_file};

pub const MAX_SUGGESTIONS: usize = 3;
pub const MAX_LABEL_CHARS: usize = 40;

/// All candidates for the screen, from the rules and the predictions, not
/// yet ranked.
pub fn candidates(pack: &ContextPack, vault_names: &BTreeSet<String>) -> Vec<Suggestion> {
    let mut candidates = rules::run_rules(&rules::RuleInput { pack, vault_names });
    candidates.extend(procedures::suggest(pack));
    candidates
}

/// The pills for the screen without the model, best first.
pub fn suggest(
    pack: &ContextPack,
    vault_names: &BTreeSet<String>,
    preferences: &Preferences,
    now: Instant,
) -> Vec<Suggestion> {
    rank(
        candidates(pack, vault_names),
        preferences,
        &screen_key(pack),
        &pack.preference_hints,
        now,
    )
}
