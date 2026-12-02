//! Voice activity detection with Silero VAD.

mod segmenter;
mod silero;
mod speech_gate;

use std::path::Path;

use segmenter::{Segmenter, SegmenterSettings};
use silero::{SileroModel, WINDOW_SAMPLES};
use speech_gate::SpeechGate;

use crate::SPEECH_SAMPLE_RATE;
use crate::error::SpeechError;

#[derive(Clone, Copy, Debug)]
pub struct VadOptions {
    pub threshold: f32,
    pub min_silence_seconds: f32,
    pub min_speech_seconds: f32,
    pub max_speech_seconds: f32,
}

impl Default for VadOptions {
    fn default() -> Self {
        Self {
            threshold: 0.5,
            min_silence_seconds: 0.3,
            min_speech_seconds: 0.2,
            max_speech_seconds: 30.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum VadEvent {
    SpeechStart,
    SpeechEnd { samples: Vec<f32> },
}

pub struct Vad {
    model: SileroModel,
    segmenter: Segmenter,
    speaking: bool,
}

impl Vad {
    pub fn new(model: &Path, options: VadOptions) -> Result<Self, SpeechError> {
        let seconds_to_samples = |seconds: f32| (SPEECH_SAMPLE_RATE as f32 * seconds) as i64;
        let min_silence_samples = seconds_to_samples(options.min_silence_seconds);
        let gate = SpeechGate::new(
            options.threshold,
            WINDOW_SAMPLES,
            seconds_to_samples(options.min_speech_seconds),
            min_silence_samples,
        );
        let settings = SegmenterSettings {
            sample_rate: SPEECH_SAMPLE_RATE,
            window_samples: WINDOW_SAMPLES,
            threshold: options.threshold,
            min_silence_samples,
            max_speech_samples: seconds_to_samples(options.max_speech_seconds) as usize,
        };
        Ok(Self {
            model: SileroModel::load(model)?,
            segmenter: Segmenter::new(settings, gate),
            speaking: false,
        })
    }

    /// Takes 16 kHz samples.
    pub fn accept(&mut self, samples: &[f32]) -> Result<Vec<VadEvent>, SpeechError> {
        let model = &mut self.model;
        self.segmenter
            .accept(samples, |window| model.probability(window))?;
        Ok(self.collect())
    }

    pub fn flush(&mut self) -> Vec<VadEvent> {
        self.segmenter.flush();
        self.collect()
    }

    pub fn reset(&mut self) -> Result<(), SpeechError> {
        self.model.reset()?;
        self.segmenter.reset();
        self.speaking = false;
        Ok(())
    }

    fn collect(&mut self) -> Vec<VadEvent> {
        let mut events = Vec::new();
        let detected = self.segmenter.speech_detected();
        if detected && !self.speaking {
            events.push(VadEvent::SpeechStart);
        }
        while let Some(samples) = self.segmenter.pop_segment() {
            events.push(VadEvent::SpeechEnd { samples });
        }
        self.speaking = detected;
        events
    }
}
