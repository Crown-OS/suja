//! Makes the pills for one press of the hotkey: the rules at once, then the
//! local model's order.

mod engine;
mod fallback;
mod pack;
mod vault;

use std::sync::{Arc, Mutex};
use std::time::Instant;

use suja_model::{CancellationToken, ChatModel};
use suja_suggest::{
    ContextPack, Feedback, Preferences, Suggestion, SuggestionCache, rank, rerank, screen_hash,
    screen_key,
};

pub use fallback::requests_access;
pub use pack::local_pack;

/// The first pills of a press.
pub enum Prepared {
    /// The focused window is fullscreen: the overlay does not open.
    Fullscreen,
    Ready(Box<Draft>),
}

pub struct Draft {
    pub pack: ContextPack,
    pub pills: Vec<Suggestion>,
    /// The pills came from the cache: the model already ordered them.
    pub cached: bool,
    screen: u64,
}

pub struct Suggester {
    /// The base model, when it may order the pills.
    model: Option<Arc<dyn ChatModel>>,
    context: Arc<suja_context::Collector>,
    preferences: Mutex<Preferences>,
    cache: Mutex<SuggestionCache>,
}

impl Suggester {
    pub fn new(model: Option<Arc<dyn ChatModel>>, context: Arc<suja_context::Collector>) -> Self {
        Self {
            model,
            context,
            preferences: Mutex::default(),
            cache: Mutex::default(),
        }
    }

    /// Whether the focused window is fullscreen now. The overlay never opens
    /// over one.
    pub fn fullscreen_focused(&self) -> bool {
        self.context
            .focused()
            .is_some_and(|window| window.fullscreen)
    }

    pub async fn prepare(&self) -> Prepared {
        let focused = self.context.focused();
        if focused.as_ref().is_some_and(|window| window.fullscreen) {
            tracing::debug!("the focused window is fullscreen: no pills");
            return Prepared::Fullscreen;
        }
        let (engine_pack, vault_names) = tokio::join!(engine::engine_pack(), vault::vault_names());
        let focus_only = engine_pack.is_none();
        let local = local_pack(focused.as_ref());
        let pack = match engine_pack {
            Some(engine_pack) => {
                tracing::debug!(
                    facts = engine_pack.facts.len(),
                    screen_lines = engine_pack.screen_text.len(),
                    predictions = engine_pack.predicted_next.len(),
                    "context pack from the engine"
                );
                let mut pack = engine::from_engine(&engine_pack);
                if pack.focus.is_none() {
                    pack.focus = local.focus;
                }
                pack
            }
            None => {
                tracing::debug!("no context pack from the engine: the focus only");
                local
            }
        };
        let screen = screen_hash(&pack, &vault_names);
        let now = Instant::now();
        let cached = self
            .cache
            .lock()
            .ok()
            .and_then(|cache| cache.get(screen, now).map(<[Suggestion]>::to_vec));
        if let Some(pills) = cached {
            return Prepared::Ready(Box::new(Draft {
                pack,
                pills,
                cached: true,
                screen,
            }));
        }
        let mut candidates = suja_suggest::candidates(&pack, &vault_names);
        if candidates.is_empty() && focus_only {
            candidates.extend(fallback::suggest(
                focused.as_ref(),
                self.context.window_access_revoked(),
            ));
        }
        let pills = match self.preferences.lock() {
            Ok(preferences) => rank(
                candidates,
                &preferences,
                &screen_key(&pack),
                &pack.preference_hints,
                now,
            ),
            Err(_) => Vec::new(),
        };
        Prepared::Ready(Box::new(Draft {
            pack,
            pills,
            cached: false,
            screen,
        }))
    }

    /// Whether a draft is final, with no model to order it.
    pub fn is_final(&self, draft: &Draft) -> bool {
        draft.cached || self.model.is_none() || draft.pills.len() < 2
    }

    /// The draft pills in the local model's order, at most
    /// [`suja_suggest::MAX_SUGGESTIONS`].
    pub async fn refine(&self, draft: Box<Draft>, cancel: CancellationToken) -> Vec<Suggestion> {
        let Some(model) = self.model.as_ref().filter(|_| !draft.cached) else {
            return draft.pills;
        };
        let mut pills = rerank::run(model.as_ref(), &draft.pack, draft.pills, cancel).await;
        pills.truncate(suja_suggest::MAX_SUGGESTIONS);
        if let Ok(mut cache) = self.cache.lock() {
            cache.put(draft.screen, pills.clone(), Instant::now());
        }
        pills
    }

    /// Learns from what the user did with the pills of `pack`.
    pub fn feedback(&self, pack: &ContextPack, shown: &[Suggestion], chosen: Option<usize>) {
        if shown.iter().any(requests_access) {
            return;
        }
        let screen = screen_key(pack);
        let now = Instant::now();
        if let Ok(mut preferences) = self.preferences.lock() {
            for (index, pill) in shown.iter().enumerate() {
                let feedback = if Some(index) == chosen {
                    Feedback::Picked
                } else {
                    Feedback::ShownNotPicked
                };
                preferences.record(&pill.kind, &screen, feedback, now);
            }
        }
        for (index, pill) in shown.iter().enumerate() {
            let choice = if Some(index) == chosen {
                engine::Choice::Picked
            } else {
                engine::Choice::Ignored
            };
            tokio::spawn(engine::remember(
                pill.kind.clone(),
                pack.project_key.clone(),
                choice,
            ));
        }
        if let Ok(mut cache) = self.cache.lock() {
            cache.clear();
        }
    }
}
