mod pocket;

use std::path::PathBuf;

pub use pocket::PocketSynthesizer;

use crate::error::SpeechError;

#[derive(Clone, Debug, PartialEq)]
pub struct Pcm {
    pub samples: Vec<f32>,
    pub sample_rate: i32,
}

#[derive(Clone, Debug)]
pub enum TtsBackend {
    /// Pocket TTS, which speaks in the voice of a reference recording.
    Pocket { reference_voice: PathBuf },
}

#[derive(Clone, Debug)]
pub struct TtsOptions {
    pub model_dir: PathBuf,
    pub backend: TtsBackend,
    pub threads: i32,
    pub speed: f32,
}

/// Gets each piece of audio while the synthesis runs. Returning `false` stops it.
pub type ChunkSink = Box<dyn FnMut(&[f32]) -> bool + Send + 'static>;

pub trait Synthesizer: Send {
    fn sample_rate(&self) -> i32;

    fn synthesize(&mut self, text: &str, on_chunk: ChunkSink) -> Result<Pcm, SpeechError>;
}
