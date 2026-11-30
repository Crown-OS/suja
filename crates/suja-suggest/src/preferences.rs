//! What the user picked and passed over, by suggestion kind and screen.
//! The context engine keeps these for good (docs/09 §25.4). sujad keeps this
//! table for the session and sends each update to the engine.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::pack::{ContextPack, PreferenceHint};

/// A dismissed kind does not show again on the same screen for this long.
pub const DISMISS_HIDES_FOR: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feedback {
    Picked,
    Dismissed,
    ShownNotPicked,
    /// The user picked it, then stopped or undid the task.
    Regretted,
}

/// A Beta(α, β) of how much the user wants a kind on a screen.
#[derive(Clone, Copy, Debug)]
struct Preference {
    alpha: f32,
    beta: f32,
    hidden_until: Option<Instant>,
}

impl Default for Preference {
    fn default() -> Self {
        Self {
            alpha: 1.0,
            beta: 1.0,
            hidden_until: None,
        }
    }
}

#[derive(Debug, Default)]
pub struct Preferences {
    table: HashMap<(String, String), Preference>,
}

/// The screen part of the key: the app and the kind of document, not its
/// name, so a `.env` in one project counts for a `.env` in the next.
pub fn screen_key(pack: &ContextPack) -> String {
    let document_kind = pack
        .document()
        .and_then(|document| document.rsplit_once('.').map(|(_, extension)| extension))
        .unwrap_or_default();
    format!("{}|{document_kind}", pack.app_id())
}

impl Preferences {
    pub fn record(&mut self, kind: &str, screen: &str, feedback: Feedback, now: Instant) {
        let preference = self
            .table
            .entry((kind.to_owned(), screen.to_owned()))
            .or_default();
        match feedback {
            Feedback::Picked => preference.alpha += 1.0,
            Feedback::Dismissed => {
                preference.beta += 1.0;
                preference.hidden_until = Some(now + DISMISS_HIDES_FOR);
            }
            Feedback::ShownNotPicked => preference.beta += 0.25,
            Feedback::Regretted => preference.beta += 2.0,
        }
    }

    /// A factor for the score: 1 with no history, up to 2 for a kind the user
    /// always picks, near 0 for one the user always passes over. `None` while
    /// the kind is hidden. This session's own record comes first; without
    /// one, the engine's `hints` count.
    pub fn factor(
        &self,
        kind: &str,
        screen: &str,
        hints: &[PreferenceHint],
        now: Instant,
    ) -> Option<f32> {
        let Some(preference) = self.table.get(&(kind.to_owned(), screen.to_owned())) else {
            return match hints.iter().find(|hint| hint.kind == kind) {
                Some(hint) if hint.hidden => None,
                Some(hint) => Some(2.0 * hint.mean.clamp(0.0, 1.0)),
                None => Some(1.0),
            };
        };
        if preference.hidden_until.is_some_and(|until| now < until) {
            return None;
        }
        Some(2.0 * preference.alpha / (preference.alpha + preference.beta))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_raise_and_passes_lower_the_factor() {
        let now = Instant::now();
        let mut preferences = Preferences::default();
        assert_eq!(preferences.factor("a", "code|env", &[], now), Some(1.0));
        preferences.record("a", "code|env", Feedback::Picked, now);
        assert!(
            preferences
                .factor("a", "code|env", &[], now)
                .is_some_and(|f| f > 1.0)
        );
        preferences.record("b", "code|env", Feedback::ShownNotPicked, now);
        assert!(
            preferences
                .factor("b", "code|env", &[], now)
                .is_some_and(|f| f < 1.0)
        );
    }

    #[test]
    fn engine_hints_count_until_this_session_has_its_own_record() {
        let now = Instant::now();
        let mut preferences = Preferences::default();
        let hints = [
            PreferenceHint {
                kind: "a".into(),
                mean: 0.9,
                hidden: false,
            },
            PreferenceHint {
                kind: "b".into(),
                mean: 0.5,
                hidden: true,
            },
        ];
        assert_eq!(preferences.factor("a", "s", &hints, now), Some(1.8));
        assert_eq!(preferences.factor("b", "s", &hints, now), None);
        preferences.record("a", "s", Feedback::ShownNotPicked, now);
        assert!(
            preferences
                .factor("a", "s", &hints, now)
                .is_some_and(|f| f < 1.0)
        );
    }

    #[test]
    fn a_dismissed_kind_hides_for_a_day() {
        let now = Instant::now();
        let mut preferences = Preferences::default();
        preferences.record("a", "kitty|", Feedback::Dismissed, now);
        assert_eq!(preferences.factor("a", "kitty|", &[], now), None);
        assert!(
            preferences
                .factor("a", "kitty|", &[], now + DISMISS_HIDES_FOR)
                .is_some()
        );
        assert_eq!(preferences.factor("a", "code|", &[], now), Some(1.0));
    }
}
