use crownui::prelude::{Listeners, Signal, Styled, View, bind, hstack, text, vstack};
use suja_proto::SuggestionItem;

use super::metrics::{
    BADGE_FILL, BADGE_SIZE, PILL_FILL, PILL_HEIGHT, PILL_HOVER, PILL_MAX_WIDTH, PILL_RADIUS,
    PILL_RIM, PILL_TEXT, TEXT_SIZE,
};
use crate::state::Overlay;

fn badge(number: impl View) -> impl View {
    vstack(number)
        .w(BADGE_SIZE)
        .h(BADGE_SIZE)
        .shrink(0.0)
        .rounded(BADGE_SIZE / 2.0)
        .bg(BADGE_FILL)
        .items_center()
        .justify_center()
}

/// One suggestion: its number key and its label. A click starts it.
pub fn pill(overlay: Overlay, item: Signal<SuggestionItem>) -> impl View {
    let number = text(bind(move |runtime| {
        item.with(runtime, |item| (item.id + 1).to_string())
    }))
    .text_size(TEXT_SIZE - 2.0)
    .font_semibold()
    .text_color(PILL_TEXT);
    let label = text(bind(move |runtime| {
        item.with(runtime, |item| item.label.clone())
    }))
    .text_size(TEXT_SIZE)
    .font_medium()
    .text_color(PILL_TEXT)
    .truncate();
    hstack((badge(number), label))
        .gap(10.0)
        .h(PILL_HEIGHT)
        .max_w(PILL_MAX_WIDTH)
        .pl(10.0)
        .pr(18.0)
        .items_center()
        .rounded(PILL_RADIUS)
        .bg(PILL_FILL)
        .border(1.0)
        .border_color(PILL_RIM)
        .hover(|style| style.bg(PILL_HOVER))
        .pointer_events_auto()
        .on_click(move |cx, event| {
            let id = item.with(cx, |item| item.id);
            overlay.choose(cx, id);
            event.stop_propagation();
        })
}

/// The pill that stands for suggestions that are still on their way.
pub fn loading_pill() -> impl View {
    hstack(
        text("Thinking…")
            .text_size(TEXT_SIZE)
            .text_color(PILL_TEXT)
            .opacity(0.7),
    )
    .h(PILL_HEIGHT)
    .px(18.0)
    .items_center()
    .rounded(PILL_RADIUS)
    .bg(PILL_FILL)
    .border(1.0)
    .border_color(PILL_RIM)
}
