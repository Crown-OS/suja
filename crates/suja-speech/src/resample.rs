use crate::error::SpeechError;
use crate::util::linear_resample::LinearResample;

/// Converts a stream of samples from one rate to another.
pub struct Resampler {
    inner: LinearResample,
}

impl Resampler {
    pub fn new(input_rate: i32, output_rate: i32) -> Result<Self, SpeechError> {
        LinearResample::for_rates(input_rate, output_rate)
            .map(|inner| Self { inner })
            .ok_or_else(|| SpeechError::Runtime(format!("resampler {input_rate} -> {output_rate}")))
    }

    pub fn process(&mut self, samples: &[f32]) -> Vec<f32> {
        self.inner.resample(samples, false)
    }

    /// The tail of the stream. The resampler then starts again.
    pub fn flush(&mut self) -> Vec<f32> {
        self.inner.resample(&[], true)
    }

    pub fn reset(&mut self) {
        self.inner.reset();
    }
}
