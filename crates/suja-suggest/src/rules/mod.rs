//! Small detectors for screens where a good task is known. Each rule is one
//! file.

mod app;
mod env_file;
mod failed_command;
mod merge_conflict;
mod pull_request;

use std::collections::BTreeSet;

use crate::pack::ContextPack;
use crate::suggestion::Suggestion;

pub use app::app_suggestion;

/// What a rule may look at besides the pack.
pub struct RuleInput<'a> {
    pub pack: &'a ContextPack,
    /// The names in the secrets manager. Empty when it is locked or not
    /// running.
    pub vault_names: &'a BTreeSet<String>,
}

type Rule = fn(&RuleInput<'_>) -> Vec<Suggestion>;

const RULES: [Rule; 4] = [
    env_file::suggest,
    failed_command::suggest,
    merge_conflict::suggest,
    pull_request::suggest,
];

pub fn run_rules(input: &RuleInput<'_>) -> Vec<Suggestion> {
    RULES.iter().flat_map(|rule| rule(input)).collect()
}
