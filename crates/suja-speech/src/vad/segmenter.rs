//! Cuts speech segments out of a stream, as the voice activity detector of sherpa-onnx does:
//! a segment starts a little before the window that the gate first called speech, and it
//! ends `min_silence` before the gate called it silence again. A segment that grows past
//! the longest speech makes the gate quicker to end it.

use std::collections::VecDeque;

use super::speech_gate::SpeechGate;
use crate::error::SpeechError;

/// After the longest speech, a segment ends at this much silence, with this threshold.
const LONG_SPEECH_MIN_SILENCE_SECONDS: f32 = 0.1;
const LONG_SPEECH_THRESHOLD: f32 = 0.9;

pub struct SegmenterSettings {
    pub sample_rate: i32,
    pub window_samples: usize,
    pub threshold: f32,
    pub min_silence_samples: i64,
    pub max_speech_samples: usize,
}

pub struct Segmenter {
    settings: SegmenterSettings,
    gate: SpeechGate,
    /// Samples from absolute position `head` on.
    buffer: VecDeque<f32>,
    head: i64,
    /// Samples that do not fill a window yet.
    pending: Vec<f32>,
    /// The absolute position where the current segment starts.
    start: Option<i64>,
    segments: VecDeque<Vec<f32>>,
}

impl Segmenter {
    pub fn new(settings: SegmenterSettings, gate: SpeechGate) -> Self {
        Self {
            settings,
            gate,
            buffer: VecDeque::new(),
            head: 0,
            pending: Vec::new(),
            start: None,
            segments: VecDeque::new(),
        }
    }

    pub fn speech_detected(&self) -> bool {
        self.start.is_some()
    }

    pub fn pop_segment(&mut self) -> Option<Vec<f32>> {
        self.segments.pop_front()
    }

    pub fn reset(&mut self) {
        self.gate.reset();
        self.buffer.clear();
        self.head = 0;
        self.pending.clear();
        self.start = None;
        self.segments.clear();
    }

    /// Takes the next samples. `probability` gives the speech probability of one window.
    pub fn accept(
        &mut self,
        samples: &[f32],
        mut probability: impl FnMut(&[f32]) -> Result<f32, SpeechError>,
    ) -> Result<(), SpeechError> {
        self.adapt_to_length();
        let window = self.settings.window_samples;
        self.pending.extend_from_slice(samples);
        if self.pending.len() < window {
            return Ok(());
        }
        let windows = self.pending.len() / window;
        let mut is_speech = false;
        for chunk in self.pending.chunks_exact(window).take(windows) {
            self.buffer.extend(chunk);
            is_speech |= self.gate.is_speech(probability(chunk)?);
        }
        self.pending.drain(..windows * window);

        let window = window as i64;
        let lead = 2 * window + self.gate.min_speech_samples();
        if is_speech {
            if self.start.is_none() {
                self.start = Some((self.tail() - lead).max(self.head));
            }
            return Ok(());
        }
        if let Some(start) = self.start.take() {
            let end = self.tail() - self.gate.min_silence_samples();
            self.segments.push_back(self.copy(start, end));
            self.discard_before(end);
        } else {
            self.discard_before(self.tail() - lead);
        }
        Ok(())
    }

    /// Ends the stream: the current segment ends here.
    pub fn flush(&mut self) {
        let Some(start) = self.start.take() else {
            return;
        };
        self.buffer.extend(self.pending.drain(..));
        let end = self.tail();
        if end > start {
            self.segments.push_back(self.copy(start, end));
            self.discard_before(end);
        }
    }

    fn adapt_to_length(&mut self) {
        let (min_silence, threshold) = if self.buffer.len() > self.settings.max_speech_samples {
            let samples = self.settings.sample_rate as f32 * LONG_SPEECH_MIN_SILENCE_SECONDS;
            (samples as i64, LONG_SPEECH_THRESHOLD)
        } else {
            (self.settings.min_silence_samples, self.settings.threshold)
        };
        self.gate.set_min_silence_samples(min_silence);
        self.gate.set_threshold(threshold);
    }

    fn tail(&self) -> i64 {
        self.head + self.buffer.len() as i64
    }

    fn copy(&self, start: i64, end: i64) -> Vec<f32> {
        let skip = (start - self.head).max(0) as usize;
        let take = (end - start).max(0) as usize;
        self.buffer.iter().skip(skip).take(take).copied().collect()
    }

    fn discard_before(&mut self, position: i64) {
        let count = (position - self.head).clamp(0, self.buffer.len() as i64);
        self.buffer.drain(..count as usize);
        self.head += count;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: i32 = 16_000;
    const WINDOW: usize = 512;

    fn segmenter() -> Segmenter {
        let min_speech = (RATE as f32 * 0.2) as i64;
        let min_silence = (RATE as f32 * 0.3) as i64;
        Segmenter::new(
            SegmenterSettings {
                sample_rate: RATE,
                window_samples: WINDOW,
                threshold: 0.5,
                min_silence_samples: min_silence,
                max_speech_samples: RATE as usize * 30,
            },
            SpeechGate::new(0.5, WINDOW, min_speech, min_silence),
        )
    }

    /// A window is speech when its samples are loud.
    fn loudness(window: &[f32]) -> Result<f32, SpeechError> {
        Ok(if window.iter().any(|s| s.abs() > 0.1) {
            0.9
        } else {
            0.05
        })
    }

    fn feed(segmenter: &mut Segmenter, samples: &[f32]) {
        for part in samples.chunks(700) {
            assert!(segmenter.accept(part, loudness).is_ok());
        }
    }

    #[test]
    fn one_utterance_gives_one_segment_that_holds_it() {
        let mut segmenter = segmenter();
        let mut audio = vec![0.0; RATE as usize];
        audio.extend(vec![0.5; RATE as usize]);
        audio.extend(vec![0.0; RATE as usize]);
        feed(&mut segmenter, &audio);
        let segment = segmenter.pop_segment().unwrap_or_default();
        assert!(segmenter.pop_segment().is_none());
        let loud = segment.iter().filter(|s| **s > 0.1).count();
        assert!(loud >= RATE as usize - WINDOW, "{loud} loud samples kept");
        assert!(
            segment.len() < 2 * RATE as usize,
            "{} samples",
            segment.len()
        );
        assert!(!segmenter.speech_detected());
    }

    #[test]
    fn silence_gives_no_segment_and_keeps_a_small_buffer() {
        let mut segmenter = segmenter();
        feed(&mut segmenter, &vec![0.0; RATE as usize * 10]);
        assert!(segmenter.pop_segment().is_none());
        assert!(segmenter.buffer.len() < RATE as usize);
    }

    #[test]
    fn flush_ends_the_speech_in_progress() {
        let mut segmenter = segmenter();
        feed(&mut segmenter, &vec![0.5; RATE as usize]);
        assert!(segmenter.speech_detected());
        segmenter.flush();
        assert!(!segmenter.speech_detected());
        assert!(
            segmenter
                .pop_segment()
                .is_some_and(|s| s.len() >= RATE as usize - WINDOW)
        );
    }
}
