//! suja-overlay: the backdrop and the pills that a tap of the suja hotkey
//! shows. It runs for the whole session and stays hidden until sujad sends
//! `OverlayShow`, so it comes up in one frame.

mod link;
mod state;
mod view;

use anyhow::Context;
use crownui::kit;
use crownui::prelude::{
    Anchor, AppConfig, KeyboardInteractivity, Layer, LayerOptions, TRANSPARENT,
};

const NAMESPACE: &str = "crownos-suja-overlay";
const FALLBACK_SIZE: (u32, u32) = (1280, 800);

fn surface() -> AppConfig {
    AppConfig::new("Suja suggestions")
        .app_id(NAMESPACE)
        .size(FALLBACK_SIZE.0, FALLBACK_SIZE.1)
        .clear_color(TRANSPARENT)
        .font(kit::inter_font().to_vec(), Some(kit::INTER_FAMILY))
        .layer(
            LayerOptions::new(NAMESPACE, Anchor::ALL)
                .layer(Layer::Overlay)
                .exclusive_zone(-1)
                .keyboard(KeyboardInteractivity::None),
        )
}

fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();
    crownui::run(view::root(), surface()).context("the overlay stopped")
}
