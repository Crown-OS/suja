//! Seeded Gaussian noise for the flow sampler of Pocket TTS: SplitMix64 for the uniform
//! numbers and the Box-Muller transform for the normal ones. The same seed gives the same
//! voice for the same text.

pub struct NormalNoise {
    state: u64,
    standard_deviation: f32,
    spare: Option<f32>,
}

impl NormalNoise {
    pub fn new(seed: u64, standard_deviation: f32) -> Self {
        Self {
            state: seed,
            standard_deviation,
            spare: None,
        }
    }

    /// Fills `values` with samples of the normal distribution with mean 0.
    pub fn fill(&mut self, values: &mut [f32]) {
        for value in values {
            *value = self.next_standard() * self.standard_deviation;
        }
    }

    fn next_standard(&mut self) -> f32 {
        if let Some(spare) = self.spare.take() {
            return spare;
        }
        let first = self.next_uniform_open();
        let second = self.next_uniform_open();
        let radius = (-2.0 * first.ln()).sqrt();
        let angle = 2.0 * std::f64::consts::PI * second;
        self.spare = Some((radius * angle.sin()) as f32);
        (radius * angle.cos()) as f32
    }

    /// A uniform number in (0, 1].
    fn next_uniform_open(&mut self) -> f64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut mixed = self.state;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        mixed ^= mixed >> 31;
        ((mixed >> 11) as f64 + 1.0) / (1u64 << 53) as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_samples_have_the_mean_and_spread_asked_for() {
        let mut noise = NormalNoise::new(7, 0.5);
        let mut values = vec![0.0; 100_000];
        noise.fill(&mut values);
        let mean = values.iter().sum::<f32>() / values.len() as f32;
        let variance = values.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / values.len() as f32;
        assert!(mean.abs() < 0.01, "mean {mean}");
        assert!(
            (variance.sqrt() - 0.5).abs() < 0.01,
            "deviation {}",
            variance.sqrt()
        );
    }

    #[test]
    fn one_seed_gives_one_sequence() {
        let mut first = [0.0; 8];
        let mut second = [0.0; 8];
        NormalNoise::new(7, 1.0).fill(&mut first);
        NormalNoise::new(7, 1.0).fill(&mut second);
        assert_eq!(first, second);
    }
}
