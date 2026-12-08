//! Settings > Local AI: whether models on this computer run through crownos-inferenced, the
//! model that talks with the user, and a local expert. These choices go before `suja.ron`.

use crownos_config::Subscription;
use crownos_config::schema::Inference;
use suja_router::{BackendConfig, CrownInferenceOptions, ExpertConfig, ModelConfig};
use tokio::sync::mpsc;

/// The exit status that asks systemd to start sujad again (see `sujad.service`).
pub const RESTART_EXIT_STATUS: u8 = 75;
const LOCAL_EXPERT: &str = "local";
const LOCAL_EXPERT_USE: &str = "harder questions that must stay on this computer";

pub fn load() -> Inference {
    crownos_config::load(Inference::SECTION)
}

/// With local models on, the chosen model talks with the user and the base of `suja.ron`
/// becomes the fallback, for when the daemon does not answer. A chosen expert comes first in
/// the experts.
pub fn apply(mut models: ModelConfig, local: &Inference) -> ModelConfig {
    if !local.enabled {
        return models;
    }
    let configured = std::mem::replace(
        &mut models.base,
        BackendConfig::CrownInference(CrownInferenceOptions {
            model: local.base_model.clone(),
            ..CrownInferenceOptions::default()
        }),
    );
    models.base_fallback = Some(configured);
    if let Some(expert) = &local.expert_model {
        models.experts.insert(
            0,
            ExpertConfig {
                name: LOCAL_EXPERT.into(),
                use_for: LOCAL_EXPERT_USE.into(),
                backend: BackendConfig::CrownInference(CrownInferenceOptions {
                    model: Some(expert.clone()),
                    ..CrownInferenceOptions::default()
                }),
            },
        );
    }
    models
}

/// Sends once when the choices differ from `loaded`. The models are wired into every part of
/// sujad, so a change restarts sujad instead of swapping them in place.
pub fn watch_changes(loaded: Inference) -> (Subscription, mpsc::UnboundedReceiver<()>) {
    let (changed_tx, changed) = mpsc::unbounded_channel();
    let subscription =
        crownos_config::subscribe_typed::<Inference, _>(Inference::SECTION, move |local| {
            if local != loaded {
                let _ = changed_tx.send(());
            }
        });
    (subscription, changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_models_go_before_the_configured_base_only_when_on() {
        let mut local = Inference::default();
        let models = apply(ModelConfig::default(), &local);
        assert!(matches!(models.base, BackendConfig::Llama(_)));
        local.enabled = true;
        local.expert_model = Some("Qwen4-35B-A3B".into());
        let models = apply(ModelConfig::default(), &local);
        assert!(
            matches!(&models.base, BackendConfig::CrownInference(options) if options.model.is_none())
        );
        assert!(matches!(
            models.base_fallback,
            Some(BackendConfig::Llama(_))
        ));
        assert!(matches!(
            models.experts.first().map(|expert| &expert.backend),
            Some(BackendConfig::CrownInference(options)) if options.model.as_deref() == Some("Qwen4-35B-A3B")
        ));
    }
}
