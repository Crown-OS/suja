//! Streaming speech recognition with the recognizer of crowndictator (`streaming-asr`, the
//! Nemotron Speech Streaming model), so CrownOS has one recognizer and one model download.
//! The model is in `~/.cache/crowndictator/models` or on the Hugging Face hub.

use streaming_asr::{StreamingRecognizer, Transcript};

use crate::error::SpeechError;
use crate::util::onnx_runtime;

#[derive(Clone, Copy, Debug, Default)]
pub struct RecognizerOptions {
    /// Runs the model on the NVIDIA GPU when CUDA starts (package onnxruntime-cuda), else
    /// on the CPU. Off by default: the GPU memory stays for the language model.
    pub prefer_gpu: bool,
    /// Permit a model hub download when the local export is absent.
    pub allow_download: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SttEvent {
    /// The text of the utterance so far. Its last words can still change.
    Partial(String),
}

pub struct Recognizer {
    inner: StreamingRecognizer,
}

impl Recognizer {
    pub fn load(options: &RecognizerOptions) -> Result<Self, SpeechError> {
        onnx_runtime::environment()?;
        Ok(Self {
            inner: if options.allow_download {
                StreamingRecognizer::load(options.prefer_gpu)?
            } else {
                StreamingRecognizer::load_local(options.prefer_gpu)?
            },
        })
    }

    pub fn transcription(&mut self) -> Transcription<'_> {
        Transcription {
            recognizer: &mut self.inner,
            stable: String::new(),
            last_text: String::new(),
        }
    }
}

pub struct Transcription<'r> {
    recognizer: &'r mut StreamingRecognizer,
    /// The words that the recognizer does not change again.
    stable: String,
    last_text: String,
}

impl Transcription<'_> {
    /// Takes 16 kHz samples.
    pub fn feed(&mut self, samples: &[f32]) -> Result<Vec<SttEvent>, SpeechError> {
        let Some(transcript) = self.recognizer.push_audio(samples)? else {
            return Ok(Vec::new());
        };
        let text = append_transcript(&mut self.stable, transcript);
        if text == self.last_text {
            return Ok(Vec::new());
        }
        self.last_text.clone_from(&text);
        Ok(vec![SttEvent::Partial(text)])
    }

    /// Ends the utterance and gives all its text. The next utterance starts empty.
    pub fn finish(&mut self) -> Result<String, SpeechError> {
        let transcript = self.recognizer.finish()?;
        let text = append_transcript(&mut self.stable, transcript);
        self.reset()?;
        Ok(text)
    }

    pub fn reset(&mut self) -> Result<(), SpeechError> {
        self.recognizer.begin()?;
        self.stable.clear();
        self.last_text.clear();
        Ok(())
    }
}

/// Adds the newly stable words to `stable` and gives the text with the guess after it.
fn append_transcript(stable: &mut String, transcript: Transcript<'_>) -> String {
    stable.push_str(transcript.newly_stable);
    format!("{stable}{}", transcript.unstable).trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_words_add_up_and_the_guess_follows_them() {
        let mut stable = String::new();
        let first = append_transcript(
            &mut stable,
            Transcript {
                newly_stable: "hello",
                unstable: " wor",
            },
        );
        assert_eq!(first, "hello wor");
        let second = append_transcript(
            &mut stable,
            Transcript {
                newly_stable: " world",
                unstable: "",
            },
        );
        assert_eq!(second, "hello world");
        assert_eq!(stable, "hello world");
    }
}
