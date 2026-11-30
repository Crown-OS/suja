use crownui::ext::{Key, KeyboardEvent, NamedKey};
use crownui::prelude::{Cx, Event};

use crate::state::Overlay;

/// 1, 2 and 3 start a pill, Escape closes the overlay. Other keys do
/// nothing while it is open.
pub fn down(cx: &mut Cx, overlay: Overlay, event: &mut Event<KeyboardEvent>) {
    if !overlay.is_shown(cx) {
        return;
    }
    match event.key {
        Key::Named(NamedKey::Escape) => overlay.dismiss(cx),
        Key::Character(digit @ '1'..='9') => {
            let id = u32::from(digit) - u32::from('1');
            overlay.choose(cx, id);
        }
        _ => return,
    }
    event.prevent_default();
    event.stop_propagation();
}
