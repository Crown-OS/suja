/// The sampling of the local model. llama-server uses these values for each request that
/// does not set its own.
#[derive(Clone, Copy, Debug)]
pub struct SamplingOptions {
    pub temperature: f32,
    pub top_p: f32,
    pub seed: u32,
}

impl Default for SamplingOptions {
    fn default() -> Self {
        Self {
            temperature: 0.15,
            top_p: 0.9,
            seed: 42,
        }
    }
}
