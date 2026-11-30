//! Suggestions by screen, so a second tap on the same screen shows them at
//! once.

use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeSet, VecDeque};
use std::hash::{Hash, Hasher};
use std::time::{Duration, Instant};

use crate::pack::ContextPack;
use crate::suggestion::Suggestion;

const CAPACITY: usize = 8;
const TIME_TO_LIVE: Duration = Duration::from_secs(120);

/// What makes two screens the same for suggestions. Recent actions and
/// predictions are left out: they change on each event, but the right pills
/// for the same screen do not.
pub fn screen_hash(pack: &ContextPack, vault_names: &BTreeSet<String>) -> u64 {
    let mut hasher = DefaultHasher::new();
    pack.focus.hash(&mut hasher);
    pack.screen_lines.hash(&mut hasher);
    pack.env_variables.hash(&mut hasher);
    pack.screen_states.hash(&mut hasher);
    vault_names.hash(&mut hasher);
    hasher.finish()
}

#[derive(Debug, Default)]
pub struct SuggestionCache {
    entries: VecDeque<(u64, Instant, Vec<Suggestion>)>,
}

impl SuggestionCache {
    pub fn get(&self, screen: u64, now: Instant) -> Option<&[Suggestion]> {
        self.entries
            .iter()
            .find(|(hash, made, _)| *hash == screen && now.duration_since(*made) < TIME_TO_LIVE)
            .map(|(_, _, suggestions)| suggestions.as_slice())
    }

    pub fn put(&mut self, screen: u64, suggestions: Vec<Suggestion>, now: Instant) {
        self.entries.retain(|(hash, _, _)| *hash != screen);
        if self.entries.len() == CAPACITY {
            self.entries.pop_back();
        }
        self.entries.push_front((screen, now, suggestions));
    }

    /// Forgets everything, for when the preferences or the vault change.
    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack::Focus;

    #[test]
    fn entries_live_for_a_while_and_follow_the_screen() {
        let now = Instant::now();
        let vault = BTreeSet::new();
        let mut pack = ContextPack {
            focus: Some(Focus {
                app_id: "code".into(),
                ..Focus::default()
            }),
            ..ContextPack::default()
        };
        let screen = screen_hash(&pack, &vault);
        let mut cache = SuggestionCache::default();
        cache.put(screen, Vec::new(), now);
        assert!(cache.get(screen, now).is_some());
        assert!(cache.get(screen, now + TIME_TO_LIVE).is_none());

        pack.recent_actions.push("copy".into());
        assert_eq!(screen_hash(&pack, &vault), screen);
        pack.screen_lines.push("new line".into());
        assert_ne!(screen_hash(&pack, &vault), screen);
    }
}
