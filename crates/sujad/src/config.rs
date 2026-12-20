use std::path::PathBuf;

use anyhow::{Context, Result};
use crownos_config::schema::Inference;
use crownos_config::{Keybind, Mods};
use serde::Deserialize;
use suja_router::{BackendConfig, LlamaConfig, ModelConfig, ron_options};
use suja_tools::ToolSettings;

use crate::local_models;
use crate::logging::LogLevel;

#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
pub struct Config {
    pub microphone_consent: bool,
    pub focused_terminal: bool,
    pub tap_terminal: bool,
    pub volume_sink: Option<String>,
    /// The chord sujad asks the compositor for. The user can give the action
    /// a different chord in the settings.
    pub hotkey: Keybind,
    /// The base model and the experts. Without it, `model_file` on llama.cpp is the base.
    pub model: Option<ModelConfig>,
    pub model_file: String,
    /// Runs speech recognition on the NVIDIA GPU (package onnxruntime-cuda). Off by
    /// default, so the GPU memory stays for the language model.
    pub stt_gpu: bool,
    pub tts: TtsConfig,
    pub searxng_url: Option<String>,
    pub brave_api_key: Option<String>,
    pub allowed_commands: Option<Vec<String>>,
    pub idle_reset_seconds: u64,
    pub min_free_vram_mib: u64,
    pub suggestions: SuggestionsConfig,
    pub desktop: DesktopConfig,
    /// How much the suja crates write to the log. `Debug` writes each step, the model of each
    /// call and its full reply. `Trace` also writes the full prompts. Neither writes the text
    /// of the selection or the clipboard.
    pub log_level: LogLevel,
    /// The choices of Settings > Local AI, which go before `model`.
    #[serde(skip)]
    pub local_models: Inference,
}

/// Desktop tasks through crownos-computer-use.
#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
pub struct DesktopConfig {
    pub enabled: bool,
    /// The expert that drives a task. Without one, the base model drives it.
    pub executor: Option<String>,
    /// The local model that reads screenshots. Without one, a loopback OpenAI-compatible base
    /// model reads them.
    pub vision: Option<VisionConfig>,
    pub max_steps: usize,
    pub time_limit_seconds: u64,
}

#[derive(Clone, Debug, Deserialize)]
pub struct VisionConfig {
    pub base_url: String,
    pub model: String,
}

impl Default for DesktopConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            executor: None,
            vision: None,
            max_steps: 30,
            time_limit_seconds: 300,
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct SuggestionsConfig {
    /// Lets the base model change the order of the pills. Off by default:
    /// until the model sees redacted screen text, it orders worse than the
    /// rules, and on a CPU it takes seconds (see docs/suggestions-plan.md §2.6).
    pub model_order: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
pub struct TtsConfig {
    pub backend: String,
    pub model_dir: String,
    pub voice: String,
    pub speed: f32,
    pub threads: i32,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            microphone_consent: false,
            focused_terminal: false,
            tap_terminal: false,
            volume_sink: None,
            hotkey: Keybind::new(Mods::META, None),
            model: None,
            model_file: LlamaConfig::default().model_file,
            stt_gpu: false,
            tts: TtsConfig::default(),
            searxng_url: None,
            brave_api_key: None,
            allowed_commands: None,
            idle_reset_seconds: 180,
            min_free_vram_mib: 4500,
            suggestions: SuggestionsConfig::default(),
            desktop: DesktopConfig::default(),
            log_level: LogLevel::default(),
            local_models: Inference::default(),
        }
    }
}

impl Default for TtsConfig {
    fn default() -> Self {
        Self {
            backend: "pocket".to_owned(),
            model_dir: "sherpa-onnx-pocket-tts-int8-2026-01-26".to_owned(),
            voice: "test_wavs/bria.wav".to_owned(),
            speed: 1.0,
            threads: 4,
        }
    }
}

impl Config {
    pub fn path() -> Option<PathBuf> {
        dirs::config_dir().map(|dir| dir.join("crownos/suja.ron"))
    }

    pub fn load(local_only: bool) -> Result<Self> {
        if local_only {
            return Self::load_file();
        }
        Ok(Self {
            local_models: local_models::load(),
            ..Self::load_file()?
        })
    }

    fn load_file() -> Result<Self> {
        let Some(path) = Self::path() else {
            return Ok(Self::default());
        };
        if !path.is_file() {
            return Ok(Self::default());
        }
        let text =
            std::fs::read_to_string(&path).with_context(|| format!("read {}", path.display()))?;
        ron_options()
            .from_str(&text)
            .with_context(|| format!("parse {}", path.display()))
    }

    pub fn model_config(&self) -> ModelConfig {
        local_models::apply(self.configured_models(), &self.local_models)
    }

    pub fn local_model(&self) -> ModelConfig {
        let base = match self.configured_models().base {
            BackendConfig::Llama(options) => options,
            _ => LlamaConfig {
                model_file: self.model_file.clone(),
                min_free_vram_mib: self.min_free_vram_mib,
                ..LlamaConfig::default()
            },
        };
        ModelConfig {
            base: BackendConfig::Llama(base),
            ..ModelConfig::default()
        }
    }

    /// The models of `suja.ron` alone.
    fn configured_models(&self) -> ModelConfig {
        self.model.clone().unwrap_or_else(|| ModelConfig {
            base: BackendConfig::Llama(LlamaConfig {
                model_file: self.model_file.clone(),
                min_free_vram_mib: self.min_free_vram_mib,
                ..LlamaConfig::default()
            }),
            ..ModelConfig::default()
        })
    }

    /// The vision model of desktop tasks: the configured one, else an OpenAI-compatible base.
    pub fn vision(&self) -> Option<VisionConfig> {
        self.desktop
            .vision
            .clone()
            .or_else(|| match self.model_config().base {
                BackendConfig::OpenAiCompatible(options) => Some(VisionConfig {
                    base_url: options.base_url,
                    model: options.model,
                }),
                _ => None,
            })
    }

    pub fn tool_settings(&self) -> ToolSettings {
        let mut settings = ToolSettings {
            searxng_url: self.searxng_url.clone(),
            brave_api_key: self.brave_api_key.clone(),
            ..ToolSettings::default()
        };
        if let Some(allowed) = &self.allowed_commands {
            settings.allowed_commands = allowed.clone();
        }
        settings
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_packaged_example_parses_and_names_an_expert() -> Result<()> {
        let config: Config =
            ron_options().from_str(include_str!("../../../packaging/suja.ron.example"))?;
        let models = config.model_config();
        assert!(matches!(models.base, BackendConfig::Llama(_)));
        assert!(models.base_fallback.is_some());
        assert_eq!(models.experts[0].name, "claude");
        assert!(config.desktop.enabled);
        assert_eq!(config.desktop.max_steps, 30);
        Ok(())
    }

    #[test]
    fn local_profile_discards_remote_routes_and_requires_opt_in() -> Result<()> {
        let mut config: Config =
            ron_options().from_str(include_str!("../../../packaging/suja.ron.example"))?;
        assert!(!config.microphone_consent);
        assert!(!config.focused_terminal);
        assert!(!config.tap_terminal);
        let Some(model) = config.model.as_mut() else {
            anyhow::bail!("missing example model")
        };
        model.base = model.experts[0].backend.clone();
        config.local_models.enabled = true;
        let local = config.local_model();
        assert!(matches!(local.base, BackendConfig::Llama(_)));
        assert!(local.experts.is_empty());
        assert!(local.base_fallback.is_none());
        Ok(())
    }

    #[test]
    fn an_old_config_keeps_its_model_file() {
        let config = Config {
            model_file: "old.gguf".into(),
            ..Config::default()
        };
        assert!(matches!(
            config.model_config().base,
            BackendConfig::Llama(llama) if llama.model_file == "old.gguf"
        ));
    }
}
