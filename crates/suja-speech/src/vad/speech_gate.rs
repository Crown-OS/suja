//! Decides from the speech probability of each window whether the speaker talks, with
//! the hysteresis of the Silero VAD reference: speech must last `min_speech` before it
//! starts, and silence must last `min_silence` before it ends. While the speaker talks, a
//! probability above `threshold - 0.15` keeps the speech going.

const HYSTERESIS: f32 = 0.15;
const LOWEST_END_THRESHOLD: f32 = 0.01;

pub struct SpeechGate {
    threshold: f32,
    window_samples: i64,
    min_speech_samples: i64,
    min_silence_samples: i64,
    triggered: bool,
    current_sample: i64,
    possible_start: i64,
    possible_end: i64,
}

impl SpeechGate {
    pub fn new(
        threshold: f32,
        window_samples: usize,
        min_speech_samples: i64,
        min_silence_samples: i64,
    ) -> Self {
        Self {
            threshold,
            window_samples: window_samples as i64,
            min_speech_samples,
            min_silence_samples,
            triggered: false,
            current_sample: 0,
            possible_start: 0,
            possible_end: 0,
        }
    }

    pub fn reset(&mut self) {
        self.triggered = false;
        self.current_sample = 0;
        self.possible_start = 0;
        self.possible_end = 0;
    }

    pub fn set_threshold(&mut self, threshold: f32) {
        self.threshold = threshold;
    }

    pub fn set_min_silence_samples(&mut self, samples: i64) {
        self.min_silence_samples = samples;
    }

    pub const fn min_speech_samples(&self) -> i64 {
        self.min_speech_samples
    }

    pub const fn min_silence_samples(&self) -> i64 {
        self.min_silence_samples
    }

    /// Takes the probability of the next window. Returns whether this window is speech.
    pub fn is_speech(&mut self, probability: f32) -> bool {
        let threshold = self.threshold;
        self.current_sample += self.window_samples;
        let above = probability > threshold;
        if above && self.possible_end != 0 {
            self.possible_end = 0;
        }
        if above && self.possible_start == 0 {
            self.possible_start = self.current_sample;
            return false;
        }
        if above && !self.triggered {
            if self.current_sample - self.possible_start < self.min_speech_samples {
                return false;
            }
            self.triggered = true;
            return true;
        }
        if probability < threshold && !self.triggered {
            self.possible_start = 0;
            self.possible_end = 0;
            return false;
        }
        let end_threshold = (threshold - HYSTERESIS).max(LOWEST_END_THRESHOLD);
        if probability > end_threshold && self.triggered {
            return true;
        }
        if probability < threshold && self.triggered {
            if self.possible_end == 0 {
                self.possible_end = self.current_sample;
            }
            if self.current_sample - self.possible_end < self.min_silence_samples {
                return true;
            }
            self.possible_start = 0;
            self.possible_end = 0;
            self.triggered = false;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gate() -> SpeechGate {
        SpeechGate::new(0.5, 512, 1024, 2048)
    }

    fn run(gate: &mut SpeechGate, probabilities: &[f32]) -> Vec<bool> {
        probabilities.iter().map(|p| gate.is_speech(*p)).collect()
    }

    #[test]
    fn speech_starts_only_after_the_minimum_speech() {
        let mut gate = gate();
        assert_eq!(
            run(&mut gate, &[0.9, 0.9, 0.9, 0.9]),
            [false, false, true, true]
        );
    }

    #[test]
    fn a_short_burst_is_not_speech() {
        let mut gate = gate();
        assert_eq!(run(&mut gate, &[0.9, 0.1, 0.9, 0.1]), [false; 4]);
    }

    #[test]
    fn speech_ends_after_the_minimum_silence() {
        let mut gate = gate();
        run(&mut gate, &[0.9, 0.9, 0.9]);
        assert_eq!(
            run(&mut gate, &[0.1, 0.1, 0.1, 0.1, 0.1, 0.1]),
            [true, true, true, true, false, false]
        );
    }

    #[test]
    fn a_dip_above_the_lower_threshold_keeps_the_speech() {
        let mut gate = gate();
        run(&mut gate, &[0.9, 0.9, 0.9]);
        assert_eq!(run(&mut gate, &[0.4; 10]), [true; 10]);
    }
}
