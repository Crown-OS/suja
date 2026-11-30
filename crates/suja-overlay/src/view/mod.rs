//! The overlay as crownui views: a full-screen layer with the backdrop, and
//! the pills in a row near the bottom with a hint under them.

mod backdrop;
mod keys;
mod metrics;
mod pill;

use crownui::prelude::{
    Cx, Listeners, Styled, View, bind, component, for_each, hstack, show, text, vstack, zstack,
};
use suja_proto::SuggestionItem;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

use crate::link::{self, OverlayEvent};
use crate::state::Overlay;
use metrics::{BOTTOM_MARGIN, HINT_SIZE, HINT_TEXT, PILL_GAP};

const HINT: &str = "Press 1, 2 or 3 · Esc to close · Hold Super to say something else";

pub fn root() -> impl View {
    component(|cx| {
        let overlay = Overlay::new(cx);
        let (events, inbox) = unbounded_channel();
        cx.spawn(link::follow(events), |_, ()| {});
        follow(cx, overlay, inbox);
        zstack((backdrop::backdrop(overlay), bottom(overlay)))
            .absolute()
            .inset(0.0)
            .pointer_events_none()
            .on_key_down(move |cx, event| keys::down(cx, overlay, event))
    })
}

fn follow(cx: &mut Cx, overlay: Overlay, mut inbox: UnboundedReceiver<OverlayEvent>) {
    let next = async move {
        let event = inbox.recv().await;
        (inbox, event)
    };
    cx.spawn(next, move |cx, (inbox, event)| {
        let Some(event) = event else {
            return;
        };
        overlay.apply(cx, event);
        follow(cx, overlay, inbox);
    });
}

fn pills(overlay: Overlay) -> impl View {
    let row = hstack((
        for_each(
            overlay.pills,
            |item: &SuggestionItem| item.id,
            move |_cx, item| pill::pill(overlay, item),
        )
        .gap(PILL_GAP),
        show(
            bind(move |runtime| overlay.loading.get(runtime)),
            pill::loading_pill,
            || vstack(()).display_none(),
        ),
    ))
    .gap(PILL_GAP)
    .items_center();
    let empty = bind(move |runtime| {
        !overlay.loading.get(runtime) && overlay.pills.with(runtime, Vec::is_empty)
    });
    vstack((
        row,
        show(
            empty,
            || {
                text("Nothing to suggest here. Hold Super to ask.")
                    .text_size(HINT_SIZE + 2.0)
                    .text_color(HINT_TEXT)
            },
            || vstack(()).display_none(),
        ),
    ))
    .items_center()
}

fn bottom(overlay: Overlay) -> impl View {
    let hint = text(HINT).text_size(HINT_SIZE).text_color(HINT_TEXT);
    vstack((pills(overlay), hint))
        .absolute()
        .inset(0.0)
        .gap(14.0)
        .pb(BOTTOM_MARGIN)
        .items_center()
        .justify_end()
        .pointer_events_none()
        .hidden(bind(move |runtime| !overlay.is_shown(runtime)))
}
