//! A pull request page in the browser: review it.

use crate::pack::{ContextPack, ScreenState};
use crate::rules::RuleInput;
use crate::suggestion::{Source, Suggestion};

fn is_pull_request_page(pack: &ContextPack) -> bool {
    let Some(focus) = &pack.focus else {
        return false;
    };
    let url = focus.url.as_deref().unwrap_or_default();
    url.contains("/pull/")
        || url.contains("/merge_requests/")
        || focus.title.contains("Pull Request #")
        || focus.title.contains("· Pull Request")
}

pub fn suggest(input: &RuleInput<'_>) -> Vec<Suggestion> {
    let pack = input.pack;
    if !pack.has_state(ScreenState::PullRequest) && !is_pull_request_page(pack) {
        return Vec::new();
    }
    let page = pack
        .focus
        .as_ref()
        .and_then(|focus| focus.url.clone())
        .unwrap_or_else(|| "the pull request in the focused browser tab".to_owned());
    vec![Suggestion {
        label: "Review this pull request".into(),
        task: format!(
            "Review {page}. Read the description and the full diff. Report real bugs, missing \
             tests and risky changes, with the file and line for each. Do not post anything, \
             approve or merge: give the review to me."
        ),
        secrets: Vec::new(),
        source: Source::Rule,
        kind: "browser.review_pull_request".into(),
        score: 0.6,
    }]
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::pack::Focus;

    #[test]
    fn a_pull_request_url_gets_a_review() {
        let pack = ContextPack {
            focus: Some(Focus {
                app_id: "firefox".into(),
                url: Some("https://github.com/crown-os/suja/pull/12".into()),
                ..Focus::default()
            }),
            ..ContextPack::default()
        };
        let suggestions = suggest(&RuleInput {
            pack: &pack,
            vault_names: &BTreeSet::new(),
        });
        assert_eq!(suggestions.len(), 1);
        assert!(suggestions[0].task.contains("/pull/12"));
    }
}
