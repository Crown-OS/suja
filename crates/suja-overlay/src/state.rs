use crownui::prelude::{Cx, KeyboardInteractivity, Runtime, Signal};
use suja_proto::SuggestionItem;

use crate::link::{self, OverlayEvent};

/// Everything the overlay's views read, as copyable handles.
#[derive(Clone, Copy)]
pub struct Overlay {
    pub shown: Signal<bool>,
    pub pills: Signal<Vec<SuggestionItem>>,
    pub loading: Signal<bool>,
}

impl Overlay {
    pub fn new(cx: &mut Cx) -> Self {
        Self {
            shown: cx.signal(false),
            pills: cx.signal(Vec::new()),
            loading: cx.signal(false),
        }
    }

    pub fn is_shown(self, runtime: &mut Runtime) -> bool {
        self.shown.get(runtime)
    }

    pub fn apply(self, cx: &mut Cx, event: OverlayEvent) {
        match event {
            OverlayEvent::Show => self.set_shown(cx, true),
            OverlayEvent::Pills { items, loading } => {
                self.pills.set(cx, items);
                self.loading.set(cx, loading);
            }
            OverlayEvent::Hide(_) => self.set_shown(cx, false),
        }
    }

    fn set_shown(self, cx: &mut Cx, shown: bool) {
        if self.shown.get(cx) == shown {
            return;
        }
        self.shown.set(cx, shown);
        cx.set_keyboard_interactivity(if shown {
            KeyboardInteractivity::Exclusive
        } else {
            KeyboardInteractivity::None
        });
        if !shown {
            self.pills.set(cx, Vec::new());
            self.loading.set(cx, false);
        }
    }

    /// The user picked the pill with `id`. The overlay closes at once; sujad
    /// confirms with `OverlayHide`.
    pub fn choose(self, cx: &mut Cx, id: u32) {
        let known = self
            .pills
            .with(cx, |pills| pills.iter().any(|pill| pill.id == id));
        if !known || !self.shown.get(cx) {
            return;
        }
        self.set_shown(cx, false);
        cx.spawn(link::choose(id), |_, ()| {});
    }

    pub fn dismiss(self, cx: &mut Cx) {
        if !self.shown.get(cx) {
            return;
        }
        self.set_shown(cx, false);
        cx.spawn(link::dismiss(), |_, ()| {});
    }
}
