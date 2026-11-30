use crownui::prelude::{
    Listeners, Material, MaterialBlur, Styled, TRANSPARENT, View, bind, vstack,
};

use super::metrics::{BACKDROP, BACKDROP_BLUR};
use crate::state::Overlay;

/// The dim, lightly blurred screen behind the pills. A click on it closes the
/// overlay. While hidden it is not drawn and takes no input, so clicks reach
/// the windows under the overlay.
pub fn backdrop(overlay: Overlay) -> impl View {
    vstack(())
        .absolute()
        .inset(0.0)
        .bg(BACKDROP)
        .material(Material {
            corner_radius: 0.0,
            border_width: 0.0,
            blur: Some(MaterialBlur {
                radius: BACKDROP_BLUR,
                tint: TRANSPARENT,
                saturation: 1.0,
            }),
            shadow: None,
        })
        .pointer_events_auto()
        .hidden(bind(move |runtime| !overlay.is_shown(runtime)))
        .on_click(move |cx, _| overlay.dismiss(cx))
}
