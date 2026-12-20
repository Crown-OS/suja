use std::sync::mpsc as std_mpsc;
use std::thread;

use anyhow::{Context, Result};
use suja_speech::Synthesizer;
use suja_speech::tts::PocketSynthesizer;
use tokio::sync::mpsc;

use crate::audio::playback::{PlaybackControl, Player};

pub struct TtsJob {
    pub turn_id: u64,
    pub text: String,
}

#[derive(Debug)]
pub enum TtsEvent {
    FirstAudio { turn_id: u64 },
    Finished { turn_id: u64 },
    PlaybackDrained { turn_id: u64 },
    Failed { turn_id: u64, message: String },
}

#[derive(Clone)]
pub struct TtsHandle {
    jobs: std_mpsc::SyncSender<TtsJob>,
    playback: PlaybackControl,
}

impl TtsHandle {
    pub fn speak(&self, turn_id: u64, text: String) -> bool {
        self.jobs.try_send(TtsJob { turn_id, text }).is_ok()
    }

    pub fn set_current_turn(&self, turn_id: u64) {
        self.playback.select(turn_id);
    }

    pub fn first_playback(&self, turn: u64) -> Option<std::time::Instant> {
        self.playback.first_playback(turn)
    }

    pub fn playback_drained(&self) -> bool {
        self.playback.drained()
    }
}

pub fn spawn(
    mut synthesizer: PocketSynthesizer,
    mut player: Player,
    events: mpsc::UnboundedSender<TtsEvent>,
) -> Result<TtsHandle> {
    let (jobs, inbox) = std_mpsc::sync_channel::<TtsJob>(16);
    let current = player.control();
    let playback = player.control();
    thread::Builder::new()
        .name("suja-tts".into())
        .spawn(move || {
            let mut spoken_turn = None;
            if let Err(error) = synthesizer.synthesize("Okay.", Box::new(|_: &[f32]| false)) {
                tracing::warn!(%error, "synthesizer warm-up failed");
            }
            while let Ok(job) = inbox.recv() {
                if !current.accepts(job.turn_id) {
                    continue;
                }
                let turn_id = job.turn_id;
                let started = std::time::Instant::now();
                let mut stalled = false;
                let result = synthesizer.stream(
                    &job.text,
                    || current.accepts(turn_id),
                    |samples| {
                        if !player.enqueue(turn_id, samples) {
                            stalled = current.accepts(turn_id);
                            return false;
                        }
                        if spoken_turn != Some(turn_id) {
                            spoken_turn = Some(turn_id);
                            let _ = events.send(TtsEvent::FirstAudio { turn_id });
                        }
                        true
                    },
                );
                if !current.accepts(turn_id) {
                    continue;
                }
                if stalled {
                    let _ = events.send(TtsEvent::Failed {
                        turn_id,
                        message: "Audio output stalled".into(),
                    });
                    continue;
                }
                tracing::debug!(
                    turn = turn_id,
                    characters = job.text.chars().count(),
                    milliseconds = started.elapsed().as_millis(),
                    ok = result.is_ok(),
                    "speech synthesized"
                );
                match result {
                    Ok(_) => {
                        let _ = events.send(TtsEvent::Finished { turn_id });
                    }
                    Err(error) => {
                        let _ = events.send(TtsEvent::Failed {
                            turn_id,
                            message: error.to_string(),
                        });
                    }
                }
            }
        })
        .context("spawn tts thread")?;
    Ok(TtsHandle { jobs, playback })
}
