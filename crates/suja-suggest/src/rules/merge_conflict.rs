//! A file with merge conflict markers: resolve the conflict.

use crate::pack::ScreenState;
use crate::rules::RuleInput;
use crate::suggestion::{Source, Suggestion};

pub fn suggest(input: &RuleInput<'_>) -> Vec<Suggestion> {
    let pack = input.pack;
    let markers = pack.screen_lines.iter().any(|line| {
        line.starts_with("<<<<<<< ") || line == "=======" || line.starts_with(">>>>>>> ")
    });
    if !markers && !pack.has_state(ScreenState::MergeConflict) {
        return Vec::new();
    }
    let document = pack.document().map_or_else(
        || "the focused file".to_owned(),
        |document| format!("the file {document}"),
    );
    vec![Suggestion {
        label: "Resolve the merge conflict".into(),
        task: format!(
            "Resolve the merge conflict in {document}. Keep the intent of both sides. If the \
             two sides do not agree, stop and ask me which one to keep. Build or test the \
             project after the change. Do not commit."
        ),
        secrets: Vec::new(),
        source: Source::Rule,
        kind: "editor.resolve_conflict".into(),
        score: 0.8,
    }]
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::pack::ContextPack;

    #[test]
    fn conflict_markers_get_a_pill() {
        let pack = ContextPack {
            screen_lines: vec!["<<<<<<< HEAD".into(), "a".into(), "=======".into()],
            ..ContextPack::default()
        };
        assert_eq!(
            suggest(&RuleInput {
                pack: &pack,
                vault_names: &BTreeSet::new()
            })
            .len(),
            1
        );
    }
}
