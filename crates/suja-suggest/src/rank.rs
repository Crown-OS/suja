use std::time::Instant;

use crate::MAX_SUGGESTIONS;
use crate::pack::PreferenceHint;
use crate::preferences::Preferences;
use crate::suggestion::Suggestion;

/// A suggestion below this score after preferences does not show. No pill is
/// better than a bad pill.
pub const MIN_SCORE: f32 = 0.3;

/// The best [`MAX_SUGGESTIONS`] of `candidates`, best first, with the
/// preferences of `screen` applied to each score.
pub fn rank(
    candidates: Vec<Suggestion>,
    preferences: &Preferences,
    screen: &str,
    hints: &[PreferenceHint],
    now: Instant,
) -> Vec<Suggestion> {
    let mut ranked: Vec<Suggestion> = candidates
        .into_iter()
        .filter_map(|mut suggestion| {
            let factor = preferences.factor(&suggestion.kind, screen, hints, now)?;
            suggestion.score *= factor;
            (suggestion.score >= MIN_SCORE).then_some(suggestion)
        })
        .collect();
    ranked.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut shown: Vec<Suggestion> = Vec::with_capacity(MAX_SUGGESTIONS);
    for suggestion in ranked {
        if shown.len() == MAX_SUGGESTIONS {
            break;
        }
        if !shown.iter().any(|other| other.label == suggestion.label) {
            shown.push(suggestion);
        }
    }
    shown
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preferences::Feedback;
    use crate::suggestion::Source;

    fn candidate(label: &str, score: f32) -> Suggestion {
        Suggestion {
            label: label.into(),
            task: String::new(),
            secrets: Vec::new(),
            source: Source::Rule,
            kind: label.into(),
            score,
        }
    }

    #[test]
    fn the_best_three_show_without_repeats_or_weak_ones() {
        let candidates = vec![
            candidate("a", 0.5),
            candidate("b", 0.9),
            candidate("a", 0.4),
            candidate("c", 0.2),
            candidate("d", 0.6),
            candidate("e", 0.45),
        ];
        let labels: Vec<String> =
            rank(candidates, &Preferences::default(), "", &[], Instant::now())
                .into_iter()
                .map(|s| s.label)
                .collect();
        assert_eq!(labels, ["b", "d", "a"]);
    }

    #[test]
    fn preferences_change_the_order() {
        let now = Instant::now();
        let mut preferences = Preferences::default();
        for _ in 0..3 {
            preferences.record("low", "s", Feedback::Picked, now);
        }
        let labels: Vec<String> = rank(
            vec![candidate("high", 0.8), candidate("low", 0.6)],
            &preferences,
            "s",
            &[],
            now,
        )
        .into_iter()
        .map(|s| s.label)
        .collect();
        assert_eq!(labels, ["low", "high"]);
    }
}
