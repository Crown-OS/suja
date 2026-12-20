mod audio;
mod config;
mod desktop;
mod hold;
mod hotkey;
mod ipc;
mod local_models;
mod logging;
mod orchestrator;
mod overlay;
mod suggest;
mod tts_thread;
mod turn;

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::AtomicU32;
use std::time::Duration;

use anyhow::{Context, Result};
use suja_agent::Agent;
use suja_proto::AssistantState;
use suja_router::load_models;
use suja_speech::tts::PocketSynthesizer;
use suja_speech::{ModelPaths, RecognizerOptions, Synthesizer, TtsBackend, TtsOptions};
use suja_tools::Registry;
use tokio::sync::{mpsc, watch};

use crate::audio::playback::Player;
use crate::config::Config;
use crate::ipc::{IpcServer, Shared};
use crate::orchestrator::{Inputs, Orchestrator, Outputs, Services};
use crate::suggest::Suggester;

#[tokio::main]
async fn main() -> Result<ExitCode> {
    let local_only = match std::env::args_os().skip(1).collect::<Vec<_>>().as_slice() {
        [] => true,
        [arg] if arg == "--local-only" => true,
        [arg] if arg == "--legacy" => false,
        _ => anyhow::bail!("usage: sujad [--local-only | --legacy]"),
    };
    let config = Config::load(local_only)?;
    if local_only && !config.microphone_consent {
        eprintln!("Suja is off. Set microphone_consent: true in suja.ron to enable hold to talk.");
        return Ok(ExitCode::SUCCESS);
    }
    if !local_only {
        logging::init(config.log_level);
    }
    let (_local_models, mut local_models_changed) = if local_only {
        (None, mpsc::unbounded_channel().1)
    } else {
        let (subscription, receiver) = local_models::watch_changes(config.local_models.clone());
        (Some(subscription), receiver)
    };

    let routes = if local_only {
        config.local_model()
    } else {
        config.model_config()
    };
    let models = load_models(&routes)
        .await
        .context("load the language models")?;
    tracing::info!(models = %models.description, "language models ready");
    let base_model = models.base.clone();
    let mut registry = Registry::default();
    let (desktop_tx, desktop) = mpsc::unbounded_channel();
    let suggestion_mode = if local_only {
        desktop::SuggestionMode::Disabled
    } else {
        registry = Registry::with_defaults(&config.tool_settings());
        desktop::register(
            &mut registry,
            &config,
            &models.base,
            &models.experts,
            desktop_tx,
        )
    };
    let agent = Arc::new(Agent::new(models.base, models.experts, Arc::new(registry)));

    let paths = ModelPaths::discover(&config.tts.model_dir).context("speech models")?;
    tracing::info!(?paths, "loading text to speech");
    let synthesizer =
        PocketSynthesizer::new(&tts_options(&config, &paths)?).context("load text to speech")?;
    tracing::info!(sample_rate = synthesizer.sample_rate(), "opening playback");
    let player = Player::start(synthesizer.sample_rate() as u32).context("open playback")?;
    tracing::info!("starting synthesis thread");
    let (tts_events_tx, tts_events) = mpsc::unbounded_channel();
    let tts = tts_thread::spawn(synthesizer, player, tts_events_tx.clone())?;

    let (speech_tx, speech) = mpsc::unbounded_channel();
    tracing::info!("loading speech recognizer");
    let recognizer = RecognizerOptions {
        prefer_gpu: config.stt_gpu,
        allow_download: !local_only,
    };
    let listen = audio::capture::spawn(&recognizer, speech_tx, base_model.accepts_audio())
        .context("speech recognizer")?;
    tracing::info!("registering the hotkey");
    let (hotkey_tx, hotkeys) = mpsc::unbounded_channel();
    hotkey::spawn(config.hotkey, hotkey_tx).context("register the hotkey")?;

    let (requests_tx, requests) = mpsc::unbounded_channel();
    let (events_tx, events_rx) = mpsc::unbounded_channel();
    let (state_tx, state_rx) = watch::channel(AssistantState::Idle);
    let context_tokens = Arc::new(AtomicU32::new(0));
    let context =
        (!local_only).then(|| Arc::new(suja_context::Collector::start(Duration::from_millis(200))));
    let suggester = context.as_ref().map(|collector| {
        Arc::new(Suggester::new(
            (config.suggestions.model_order && base_model.accepts_tools()).then_some(base_model),
            collector.clone(),
        ))
    });
    let ipc = (!local_only)
        .then(|| {
            IpcServer::bind(
                Shared {
                    state: state_rx,
                    model: models.description,
                    tts_backend: config.tts.backend.clone(),
                    context_tokens: context_tokens.clone(),
                },
                requests_tx,
                events_rx,
            )
        })
        .transpose()?;
    let orchestrator = Orchestrator::new(
        Inputs {
            requests,
            hotkeys,
            speech,
            tts: tts_events,
            desktop,
        },
        Outputs {
            events: events_tx,
            state: state_tx,
            context_tokens,
        },
        Services {
            volume: config
                .volume_sink
                .filter(|_| local_only)
                .map(|name| (name, Arc::default())),
            focused_terminal: local_only && config.focused_terminal,
            tap_terminal: local_only && config.focused_terminal && config.tap_terminal,
            agent,
            context,
            suggester,
            suggestion_mode,
            listen,
            tts,
            tts_events: tts_events_tx,
            idle_reset: Duration::from_secs(config.idle_reset_seconds),
        },
    );
    tracing::info!(preferred_hotkey = %config.hotkey, "sujad ready");
    tokio::select! {
        result = async { match ipc { Some(server) => server.run().await, None => std::future::pending().await } } => result.map(|()| ExitCode::SUCCESS),
        result = orchestrator.run() => result.map(|()| ExitCode::SUCCESS),
        _ = terminate() => Ok(ExitCode::SUCCESS),
        Some(()) = local_models_changed.recv() => {
            tracing::info!("the model settings changed, restarting");
            Ok(ExitCode::from(local_models::RESTART_EXIT_STATUS))
        }
    }
}

async fn terminate() {
    let mut sigterm = match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
    {
        Ok(signal) => signal,
        Err(_) => return std::future::pending().await,
    };
    sigterm.recv().await;
}

fn tts_options(config: &Config, paths: &ModelPaths) -> Result<TtsOptions> {
    let backend = match config.tts.backend.as_str() {
        "pocket" => TtsBackend::Pocket {
            reference_voice: resolve_voice(&paths.tts_dir, &config.tts.voice),
        },
        other => anyhow::bail!("unknown tts backend `{other}`"),
    };
    Ok(TtsOptions {
        model_dir: paths.tts_dir.clone(),
        backend,
        threads: config.tts.threads,
        speed: config.tts.speed,
    })
}

fn resolve_voice(model_dir: &std::path::Path, voice: &str) -> PathBuf {
    let path = PathBuf::from(voice);
    if path.is_absolute() {
        path
    } else {
        model_dir.join(path)
    }
}
