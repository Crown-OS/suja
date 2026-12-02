//! A streaming windowed-sinc resampler for a ratio of two whole sample rates, as in Kaldi
//! (`LinearResample` of kaldi-native-fbank, which sherpa-onnx used): each output sample is
//! a dot product of a Hann-windowed sinc low-pass filter with the input around it.

use std::f64::consts::PI;

pub struct LinearResample {
    rate_in: i64,
    rate_out: i64,
    cutoff: f64,
    zeros: i64,
    input_per_unit: i64,
    output_per_unit: i64,
    /// For each output sample of one unit: the first input sample and the filter weights.
    first_index: Vec<i64>,
    weights: Vec<Vec<f32>>,
    input_offset: i64,
    output_offset: i64,
    /// The end of the earlier input that the next output samples still need.
    remainder: Vec<f32>,
}

impl LinearResample {
    /// `None` when a rate is not positive or the cutoff is above half of a rate.
    pub fn new(rate_in: i32, rate_out: i32, cutoff: f32, zeros: i32) -> Option<Self> {
        let (rate_in, rate_out, cutoff, zeros) = (
            i64::from(rate_in),
            i64::from(rate_out),
            f64::from(cutoff),
            i64::from(zeros),
        );
        let valid = rate_in > 0
            && rate_out > 0
            && cutoff > 0.0
            && cutoff * 2.0 <= rate_in as f64
            && cutoff * 2.0 <= rate_out as f64
            && zeros > 0;
        if !valid {
            return None;
        }
        let base = greatest_common_divisor(rate_in, rate_out);
        let mut resampler = Self {
            rate_in,
            rate_out,
            cutoff,
            zeros,
            input_per_unit: rate_in / base,
            output_per_unit: rate_out / base,
            first_index: Vec::new(),
            weights: Vec::new(),
            input_offset: 0,
            output_offset: 0,
            remainder: Vec::new(),
        };
        resampler.set_indexes_and_weights();
        Some(resampler)
    }

    /// The default filter for a conversion: a cutoff just under half of the lower rate,
    /// six zero crossings.
    pub fn for_rates(rate_in: i32, rate_out: i32) -> Option<Self> {
        let cutoff = 0.99 * 0.5 * rate_in.min(rate_out) as f32;
        Self::new(rate_in, rate_out, cutoff, 6)
    }

    pub fn reset(&mut self) {
        self.input_offset = 0;
        self.output_offset = 0;
        self.remainder.clear();
    }

    /// Resamples the next part of the input. With `flush`, the input ends here: the output
    /// includes the tail and the resampler starts again.
    pub fn resample(&mut self, input: &[f32], flush: bool) -> Vec<f32> {
        let input_len = input.len() as i64;
        let total_input = self.input_offset + input_len;
        let total_output = self
            .output_samples(total_input, flush)
            .max(self.output_offset);
        let mut output = Vec::with_capacity((total_output - self.output_offset) as usize);
        for sample_out in self.output_offset..total_output {
            let unit = sample_out / self.output_per_unit;
            let wrapped = (sample_out - unit * self.output_per_unit) as usize;
            let first = self.first_index[wrapped] + unit * self.input_per_unit - self.input_offset;
            let weights = &self.weights[wrapped];
            let value = weights
                .iter()
                .enumerate()
                .map(|(offset, weight)| {
                    let index = first + offset as i64;
                    let sample = if index >= 0 {
                        input.get(index as usize).copied().unwrap_or(0.0)
                    } else {
                        let back = self.remainder.len() as i64 + index;
                        usize::try_from(back)
                            .ok()
                            .and_then(|back| self.remainder.get(back))
                            .copied()
                            .unwrap_or(0.0)
                    };
                    weight * sample
                })
                .sum();
            output.push(value);
        }
        if flush {
            self.reset();
        } else {
            self.keep_remainder(input);
            self.input_offset = total_input;
            self.output_offset = total_output;
        }
        output
    }

    fn window_width(&self) -> f64 {
        self.zeros as f64 / (2.0 * self.cutoff)
    }

    fn output_samples(&self, input_samples: i64, flush: bool) -> i64 {
        let tick_rate = least_common_multiple(self.rate_in, self.rate_out);
        let ticks_per_input = tick_rate / self.rate_in;
        let mut interval_ticks = input_samples * ticks_per_input;
        if !flush {
            interval_ticks -= (self.window_width() * tick_rate as f64).floor() as i64;
        }
        if interval_ticks <= 0 {
            return 0;
        }
        let ticks_per_output = tick_rate / self.rate_out;
        let mut last_output = interval_ticks / ticks_per_output;
        if last_output * ticks_per_output == interval_ticks {
            last_output -= 1;
        }
        last_output + 1
    }

    fn set_indexes_and_weights(&mut self) {
        let width = self.window_width();
        for output in 0..self.output_per_unit {
            let output_time = output as f64 / self.rate_out as f64;
            let first = ((output_time - width) * self.rate_in as f64).ceil() as i64;
            let last = ((output_time + width) * self.rate_in as f64).floor() as i64;
            let weights = (first..=last)
                .map(|input| {
                    let input_time = input as f64 / self.rate_in as f64;
                    (self.filter(input_time - output_time) / self.rate_in as f64) as f32
                })
                .collect();
            self.first_index.push(first);
            self.weights.push(weights);
        }
    }

    fn filter(&self, time: f64) -> f64 {
        let window = if time.abs() < self.window_width() {
            0.5 * (1.0 + (2.0 * PI * self.cutoff / self.zeros as f64 * time).cos())
        } else {
            0.0
        };
        let sinc = if time == 0.0 {
            2.0 * self.cutoff
        } else {
            (2.0 * PI * self.cutoff * time).sin() / (PI * time)
        };
        sinc * window
    }

    fn keep_remainder(&mut self, input: &[f32]) {
        let needed = (self.rate_in as f64 * self.zeros as f64 / self.cutoff).ceil() as usize;
        let mut joined = std::mem::take(&mut self.remainder);
        joined.extend_from_slice(input);
        let start = joined.len().saturating_sub(needed);
        let mut kept = vec![0.0; needed - (joined.len() - start)];
        kept.extend_from_slice(&joined[start..]);
        self.remainder = kept;
    }
}

const fn greatest_common_divisor(mut a: i64, mut b: i64) -> i64 {
    while b != 0 {
        let rest = a % b;
        a = b;
        b = rest;
    }
    a
}

const fn least_common_multiple(a: i64, b: i64) -> i64 {
    a / greatest_common_divisor(a, b) * b
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(rate: i32, frequency: f32, seconds: f32) -> Vec<f32> {
        (0..(rate as f32 * seconds) as usize)
            .map(|index| {
                (2.0 * std::f32::consts::PI * frequency * index as f32 / rate as f32).sin()
            })
            .collect()
    }

    fn resampled_in_pieces(samples: &[f32], piece: usize, from: i32, to: i32) -> Vec<f32> {
        let Some(mut resampler) = LinearResample::for_rates(from, to) else {
            return Vec::new();
        };
        let mut output = Vec::new();
        for part in samples.chunks(piece) {
            output.extend(resampler.resample(part, false));
        }
        output.extend(resampler.resample(&[], true));
        output
    }

    #[test]
    fn invalid_rates_are_refused() {
        assert!(LinearResample::for_rates(0, 16_000).is_none());
        assert!(LinearResample::new(16_000, 16_000, 9_000.0, 6).is_none());
    }

    #[test]
    fn the_output_has_the_new_rate_and_keeps_a_tone() {
        let input = sine(48_000, 440.0, 1.0);
        let output = resampled_in_pieces(&input, 960, 48_000, 16_000);
        assert!(
            (output.len() as i64 - 16_000).abs() <= 1,
            "{}",
            output.len()
        );
        let expected = sine(16_000, 440.0, 1.0);
        let error = output[200..15_800]
            .iter()
            .zip(&expected[200..15_800])
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(error < 0.02, "largest error {error}");
    }

    #[test]
    fn pieces_give_the_same_output_as_one_call() {
        let input = sine(22_050, 300.0, 0.5);
        let whole = resampled_in_pieces(&input, input.len(), 22_050, 24_000);
        let pieces = resampled_in_pieces(&input, 333, 22_050, 24_000);
        assert_eq!(whole.len(), pieces.len());
        assert!(whole.iter().zip(&pieces).all(|(a, b)| (a - b).abs() < 1e-5));
    }

    #[test]
    fn a_tone_above_the_new_band_is_removed() {
        let input = sine(48_000, 12_000.0, 0.5);
        let output = resampled_in_pieces(&input, 480, 48_000, 16_000);
        let loudest = output[100..output.len() - 100]
            .iter()
            .fold(0.0f32, |peak, sample| peak.max(sample.abs()));
        assert!(loudest < 0.01, "aliased level {loudest}");
    }
}
