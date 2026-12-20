//! Apply the base model and local expert from Settings > Local AI.

use crownos_config::Subscription;
use crownos_config::schema::Inference;
use crownos_config::schema::inference::SujaProvider;
use suja_router::{BackendConfig, CrownInferenceOptions, ExpertConfig, ModelConfig};
use tokio::sync::mpsc;

/// The exit status that asks systemd to start sujad again (see `sujad.service`).
pub const RESTART_EXIT_STATUS: u8 = 75;
const LOCAL_EXPERT: &str = "local";
const LOCAL_EXPERT_USE: &str = "harder questions that must stay on this computer";

pub fn load() -> Inference {
    crownos_config::load(Inference::SECTION)
}

fn base_override(models: &ModelConfig, settings: &Inference) -> Option<BackendConfig> {
    let mut configured =
        std::iter::once(&models.base).chain(models.experts.iter().map(|expert| &expert.backend));
    match settings.suja_provider {
        SujaProvider::Automatic if !settings.enabled => None,
        SujaProvider::Automatic => Some(BackendConfig::CrownInference(CrownInferenceOptions {
            model: settings.base_model.clone(),
            ..Default::default()
        })),
        SujaProvider::Codex => {
            let mut options = configured
                .find_map(|backend| match backend {
                    BackendConfig::Codex(options) => Some(options.clone()),
                    _ => None,
                })
                .unwrap_or_default();
            options.model.clone_from(&settings.codex_model);
            Some(BackendConfig::Codex(options))
        }
        SujaProvider::ClaudeCode => {
            let mut options = configured
                .find_map(|backend| match backend {
                    BackendConfig::ClaudeCode(options) => Some(options.clone()),
                    _ => None,
                })
                .unwrap_or_default();
            options.model.clone_from(&settings.claude_code_model);
            Some(BackendConfig::ClaudeCode(options))
        }
    }
}

pub fn apply(mut models: ModelConfig, local: &Inference) -> ModelConfig {
    if let Some(base) = base_override(&models, local) {
        models.base_fallback = Some(std::mem::replace(&mut models.base, base));
    }
    if local.enabled
        && let Some(expert) = &local.expert_model
    {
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
    use suja_router::{ClaudeCodeOptions, CodexOptions};

    #[test]
    fn selecting_an_expert_as_base_keeps_its_program_and_leaves_the_expert_alone() {
        let configured = ModelConfig {
            experts: vec![ExpertConfig {
                name: "code".into(),
                use_for: "code".into(),
                backend: BackendConfig::Codex(CodexOptions {
                    program: "/opt/bin/codex".into(),
                    model: Some("expert".into()),
                    ..Default::default()
                }),
            }],
            ..Default::default()
        };
        let settings = Inference {
            suja_provider: SujaProvider::Codex,
            ..Default::default()
        };
        let models = apply(configured.clone(), &settings);
        assert!(
            matches!(models.base, BackendConfig::Codex(options) if options.program == "/opt/bin/codex" && options.model.is_none())
        );
        assert_eq!(models.experts, configured.experts);
    }

    #[test]
    fn switching_providers_keeps_their_model_ids_and_restores_the_configured_base() {
        let configured = ModelConfig::default();
        let mut settings = Inference {
            suja_provider: SujaProvider::Codex,
            codex_model: Some("codex-test".into()),
            claude_code_model: Some("sonnet".into()),
            ..Default::default()
        };
        let codex = apply(configured.clone(), &settings);
        assert!(
            matches!(codex.base, BackendConfig::Codex(options) if options.model == settings.codex_model)
        );
        settings.suja_provider = SujaProvider::ClaudeCode;
        let claude = apply(configured.clone(), &settings);
        assert!(
            matches!(claude.base, BackendConfig::ClaudeCode(options) if options.model == settings.claude_code_model)
        );
        settings.suja_provider = SujaProvider::Automatic;
        assert_eq!(apply(configured.clone(), &settings), configured);
    }

    #[test]
    fn cli_defaults_override_local_inference_but_keep_the_local_expert() {
        for suja_provider in [SujaProvider::Codex, SujaProvider::ClaudeCode] {
            let settings = Inference {
                enabled: true,
                suja_provider,
                base_model: Some("gemma".into()),
                expert_model: Some("qwen".into()),
                ..Default::default()
            };
            let models = apply(ModelConfig::default(), &settings);
            assert!(matches!(
                models.base,
                BackendConfig::Codex(CodexOptions { model: None, .. })
                    | BackendConfig::ClaudeCode(ClaudeCodeOptions { model: None, .. })
            ));
            assert!(
                matches!(models.experts.first().map(|expert| &expert.backend),
                Some(BackendConfig::CrownInference(options)) if options.model.as_deref() == Some("qwen"))
            );
        }
    }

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
