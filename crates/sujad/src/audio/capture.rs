use std::sync::mpsc as std_mpsc;
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result};
use crownui_audio::{FrameConsumer, Microphone, MicrophoneOptions, MicrophoneStream};
use suja_model::AudioInput;
use suja_speech::util::pcm::rms_level;
use suja_speech::{Recognizer, RecognizerOptions, Resampler, SPEECH_SAMPLE_RATE, SttEvent};
use tokio::sync::mpsc;

const CAPTURE_RATE: i32 = 48_000;
const LEVEL_EVERY_FRAMES: usize = 5;
const RELEASE_TAIL: Duration = Duration::from_millis(300);
const MAX_AUDIO_SAMPLES: usize = SPEECH_SAMPLE_RATE as usize * 30;

pub enum SpeechEvent {
    Level(f32),
    Partial(String),
    Final {
        text: String,
        audio: Option<AudioInput>,
    },
    Failed(String),
}

pub struct CaptureEvent {
    pub recording: u64,
    pub event: SpeechEvent,
}

pub enum ListenCommand {
    Start(u64),
    Stop,
    Discard,
}

#[derive(Clone)]
pub struct ListenHandle {
    commands: std_mpsc::Sender<ListenCommand>,
}

impl ListenHandle {
    pub fn start(&self, recording: u64) {
        let _ = self.commands.send(ListenCommand::Start(recording));
    }

    pub fn stop(&self) {
        let _ = self.commands.send(ListenCommand::Stop);
    }

    /// Closes the microphone without a transcript.
    pub fn discard(&self) {
        let _ = self.commands.send(ListenCommand::Discard);
    }
}

pub fn spawn(
    options: &RecognizerOptions,
    events: mpsc::UnboundedSender<CaptureEvent>,
    capture_audio: bool,
) -> Result<ListenHandle> {
    let (commands, inbox) = std_mpsc::channel();
    let (loaded, load_result) = std_mpsc::channel();
    let options = *options;
    // The recognizer stays on the thread that loads it: it is not `Send`.
    thread::Builder::new()
        .name("suja-speech".into())
        .spawn(move || match Recognizer::load(&options) {
            Ok(recognizer) => {
                let _ = loaded.send(Ok(()));
                run(recognizer, inbox, events, capture_audio);
            }
            Err(error) => {
                let _ = loaded.send(Err(error));
            }
        })
        .context("spawn speech thread")?;
    load_result
        .recv()
        .context("the speech thread ended")?
        .context("load recognizer")?;
    Ok(ListenHandle { commands })
}

struct Listening {
    _stream: MicrophoneStream,
    frames: FrameConsumer,
    resampler: Resampler,
    frame_count: usize,
    recording: u64,
    audio: Option<Vec<f32>>,
}

impl Listening {
    fn retain_audio(&mut self, samples: &[f32]) {
        if let Some(audio) = self.audio.as_mut() {
            if audio.len() + samples.len() > MAX_AUDIO_SAMPLES {
                tracing::debug!(
                    recording = self.recording,
                    "the recording is over 30 seconds: the model gets the transcript only"
                );
                self.audio = None;
            } else {
                audio.extend_from_slice(samples);
            }
        }
    }

    fn emit(&self, events: &mpsc::UnboundedSender<CaptureEvent>, event: SpeechEvent) {
        let _ = events.send(CaptureEvent {
            recording: self.recording,
            event,
        });
    }
}

fn open_microphone(recording: u64, capture_audio: bool) -> Result<Listening> {
    let mut stream = Microphone::open(MicrophoneOptions::default()).context("open microphone")?;
    let frames = stream
        .take_frames()
        .context("microphone frames already taken")?;
    Ok(Listening {
        _stream: stream,
        frames,
        resampler: Resampler::new(CAPTURE_RATE, SPEECH_SAMPLE_RATE).context("resampler")?,
        frame_count: 0,
        recording,
        audio: capture_audio.then(Vec::new),
    })
}

fn run(
    mut recognizer: Recognizer,
    inbox: std_mpsc::Receiver<ListenCommand>,
    events: mpsc::UnboundedSender<CaptureEvent>,
    capture_audio: bool,
) {
    let mut transcription = recognizer.transcription();
    let mut listening: Option<Listening> = None;
    loop {
        let command = match &listening {
            Some(_) => inbox.try_recv().ok(),
            None => match inbox.recv() {
                Ok(command) => Some(command),
                Err(_) => return,
            },
        };
        match command {
            Some(ListenCommand::Start(recording)) if listening.is_none() => {
                let failure = match open_microphone(recording, capture_audio) {
                    Ok(mic) => match transcription.reset() {
                        Ok(()) => {
                            tracing::debug!(recording, capture_audio, "microphone streaming");
                            listening = Some(mic);
                            None
                        }
                        Err(error) => Some(error.to_string()),
                    },
                    Err(error) => Some(error.to_string()),
                };
                if let Some(message) = failure {
                    let _ = events.send(CaptureEvent {
                        recording,
                        event: SpeechEvent::Failed(message),
                    });
                }
            }
            Some(ListenCommand::Stop) => {
                if let Some(mut mic) = listening.take() {
                    thread::sleep(RELEASE_TAIL);
                    drain(&mut mic, &mut transcription, &events);
                    let tail = mic.resampler.flush();
                    mic.retain_audio(&tail);
                    let result = transcription
                        .feed(&tail)
                        .and_then(|_| transcription.finish());
                    let event = match result {
                        Ok(text) => SpeechEvent::Final {
                            text,
                            audio: mic.audio.take().filter(|samples| !samples.is_empty()).map(
                                |samples| AudioInput {
                                    samples,
                                    sample_rate: SPEECH_SAMPLE_RATE as u32,
                                },
                            ),
                        },
                        Err(error) => SpeechEvent::Failed(error.to_string()),
                    };
                    mic.emit(&events, event);
                }
            }
            Some(ListenCommand::Discard) => listening = None,
            _ => {}
        }
        if let Some(mic) = listening.as_mut()
            && !drain(mic, &mut transcription, &events)
        {
            thread::sleep(Duration::from_millis(2));
        }
    }
}

fn drain(
    mic: &mut Listening,
    transcription: &mut suja_speech::Transcription<'_>,
    events: &mpsc::UnboundedSender<CaptureEvent>,
) -> bool {
    let mut any = false;
    while let Ok(frame) = mic.frames.pop() {
        any = true;
        mic.frame_count += 1;
        if mic.frame_count.is_multiple_of(LEVEL_EVERY_FRAMES) {
            mic.emit(events, SpeechEvent::Level(rms_level(&frame.samples)));
        }
        let samples = mic.resampler.process(&frame.samples);
        mic.retain_audio(&samples);
        match transcription.feed(&samples) {
            Ok(updates) => {
                for SttEvent::Partial(text) in updates {
                    mic.emit(events, SpeechEvent::Partial(text));
                }
            }
            Err(error) => mic.emit(events, SpeechEvent::Failed(error.to_string())),
        }
    }
    any
}
