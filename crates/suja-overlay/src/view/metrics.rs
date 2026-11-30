//! Sizes and colours of the overlay. The backdrop matches the agent
//! workspace watch view.

use crownui::prelude::{Color, rgba};

pub const BACKDROP: Color = rgba(0x0404044d);
pub const BACKDROP_BLUR: f32 = 6.0;

pub const PILL_FILL: Color = rgba(0x161618e0);
pub const PILL_HOVER: Color = rgba(0x26262af0);
pub const PILL_RIM: Color = rgba(0xffffff24);
pub const PILL_TEXT: Color = rgba(0xf4f4f5ff);
pub const BADGE_FILL: Color = rgba(0xffffff1f);
pub const HINT_TEXT: Color = rgba(0xffffffb3);

pub const PILL_HEIGHT: f32 = 44.0;
pub const PILL_RADIUS: f32 = 22.0;
pub const PILL_MAX_WIDTH: f32 = 420.0;
pub const BADGE_SIZE: f32 = 24.0;
pub const PILL_GAP: f32 = 12.0;
pub const BOTTOM_MARGIN: f32 = 96.0;
pub const TEXT_SIZE: f32 = 15.0;
pub const HINT_SIZE: f32 = 13.0;
