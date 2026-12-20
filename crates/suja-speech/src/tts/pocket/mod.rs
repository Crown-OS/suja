//! Pocket TTS on ONNX Runtime, as sherpa-onnx runs its int8 export
//! (sherpa-onnx-pocket-tts-int8-2026-01-26): the main model is primed with the voice and
//! the text, then makes one latent frame per step (each from noise through a few flow
//! steps) until the end logit rises, and the Mimi decoder turns the frames into audio.

mod model;
mod text;
mod tokenizer;

use std::path::Path;

use model::{EMBEDDING_WIDTH, LATENT_WIDTH, PocketModel};
use ort::value::{Tensor, TensorRef};
use tokenizer::Tokenizer;

use crate::error::SpeechError;
use crate::models::require;
use crate::tts::{ChunkSink, Pcm, Synthesizer, TtsBackend, TtsOptions};
use crate::util::linear_resample::LinearResample;
use crate::util::normal_noise::NormalNoise;

const SAMPLE_RATE: i32 = 24_000;
const MAX_FRAMES: usize = 500;
const FRAMES_AFTER_END: usize = 3;
/// The end logit above which the speech ends.
const END_LOGIT: f32 = -4.0;
const TEMPERATURE: f32 = 0.7;
const FLOW_STEPS: usize = 5;
const DECODER_CHUNK_FRAMES: usize = 5;
const MAX_REFERENCE_SECONDS: usize = 10;
const NOISE_SEED: u64 = 7;

pub struct PocketSynthesizer {
    model: PocketModel,
    tokenizer: Tokenizer,
    /// The latents of the reference voice, `[1, frames, 1024]`.
    voice: (Vec<i64>, Vec<f32>),
}

impl PocketSynthesizer {
    pub fn new(options: &TtsOptions) -> Result<Self, SpeechError> {
        let directory = &options.model_dir;
        let TtsBackend::Pocket { reference_voice } = &options.backend;
        let threads = usize::try_from(options.threads).unwrap_or(1);
        let mut model = PocketModel::load(directory, threads)?;
        let tokenizer = Tokenizer::load(
            require(&directory.join("vocab.json"))?,
            require(&directory.join("token_scores.json"))?,
        )?;
        let voice = model.encode_voice(&reference_audio(reference_voice)?)?;
        Ok(Self {
            model,
            tokenizer,
            voice,
        })
    }

    /// Stream without retaining a second copy of the utterance. Check cancellation
    /// before each latent frame, including during the first decoder batch.
    pub fn stream(
        &mut self,
        text: &str,
        live: impl Fn() -> bool,
        mut sink: impl FnMut(&[f32]) -> bool,
    ) -> Result<(), SpeechError> {
        for piece in text::pieces(text) {
            if !live() || !self.stream_piece(&piece, &live, &mut sink)? {
                break;
            }
        }
        Ok(())
    }

    fn stream_piece(
        &mut self,
        piece: &str,
        live: &impl Fn() -> bool,
        sink: &mut impl FnMut(&[f32]) -> bool,
    ) -> Result<bool, SpeechError> {
        let mut noise = NormalNoise::new(NOISE_SEED, TEMPERATURE.sqrt());
        let token_ids = self.tokenizer.encode(piece);
        let text = self.model.condition_text(&token_ids)?;
        let mut states = self.model.main_states()?;
        let no_frames = Tensor::from_array(([1usize, 0, LATENT_WIDTH], Vec::<f32>::new()))?;
        let (voice_shape, voice_values) = &self.voice;
        let voice = TensorRef::from_array_view((voice_shape.as_slice(), voice_values.as_slice()))?;
        self.model
            .step_main((&no_frames).into(), voice.into(), &mut states)?;
        self.model
            .step_main((&no_frames).into(), (&text).into(), &mut states)?;

        let no_text = Tensor::from_array(([1usize, 0, EMBEDDING_WIDTH], Vec::<f32>::new()))?;
        let mut current = vec![f32::NAN; LATENT_WIDTH];
        let mut decoder = self.model.decoder_states()?;
        let mut latents = Vec::with_capacity(DECODER_CHUNK_FRAMES * LATENT_WIDTH);
        let mut end_step = None;
        for step in 0..MAX_FRAMES {
            if !live() {
                return Ok(false);
            }
            let frame =
                TensorRef::from_array_view(([1usize, 1, LATENT_WIDTH], current.as_slice()))?;
            let (conditioning, end_logit) =
                self.model
                    .step_main(frame.into(), (&no_text).into(), &mut states)?;
            if end_step.is_none() && end_logit > END_LOGIT {
                end_step = Some(step);
            }
            // As in the reference, an end at the first step does not stop the loop.
            if end_step.is_some_and(|end| end > 0 && step >= end + FRAMES_AFTER_END) {
                break;
            }
            current = self.next_latent(&conditioning, &mut noise)?;
            latents.extend_from_slice(&current);
            if latents.len() == DECODER_CHUNK_FRAMES * LATENT_WIDTH {
                let pcm = self.model.decode(&latents, &mut decoder)?;
                if !live() || !sink(&pcm) {
                    return Ok(false);
                }
                latents.clear();
            }
        }
        if latents.is_empty() {
            return Ok(true);
        }
        let pcm = self.model.decode(&latents, &mut decoder)?;
        Ok(live() && sink(&pcm))
    }

    /// Integrates the flow from noise at time 0 to the latent at time 1 with Euler steps.
    fn next_latent(
        &mut self,
        conditioning: &[f32],
        noise: &mut NormalNoise,
    ) -> Result<Vec<f32>, SpeechError> {
        let mut x = vec![0.0; LATENT_WIDTH];
        noise.fill(&mut x);
        let dt = 1.0 / FLOW_STEPS as f32;
        for step in 0..FLOW_STEPS {
            let s = step as f32 / FLOW_STEPS as f32;
            let direction = self.model.flow_direction(conditioning, s, s + dt, &x)?;
            for (value, change) in x.iter_mut().zip(direction) {
                *value += dt * change;
            }
        }
        Ok(x)
    }
}

impl Synthesizer for PocketSynthesizer {
    fn sample_rate(&self) -> i32 {
        SAMPLE_RATE
    }

    fn synthesize(&mut self, text: &str, mut on_chunk: ChunkSink) -> Result<Pcm, SpeechError> {
        let mut samples = Vec::new();
        self.stream(
            text,
            || true,
            |audio| {
                samples.extend_from_slice(audio);
                on_chunk(audio)
            },
        )?;
        Ok(Pcm {
            samples,
            sample_rate: SAMPLE_RATE,
        })
    }
}

/// The reference recording as 24 kHz mono, at most ten seconds long.
fn reference_audio(path: &Path) -> Result<Vec<f32>, SpeechError> {
    let unreadable = |error: hound::Error| {
        SpeechError::Runtime(format!("reference voice {}: {error}", path.display()))
    };
    let mut reader = hound::WavReader::open(require(path)?).map_err(unreadable)?;
    let spec = reader.spec();
    let channels = usize::from(spec.channels.max(1));
    let interleaved: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => reader.samples::<f32>().collect::<Result<_, _>>(),
        hound::SampleFormat::Int => {
            let scale = (1u64 << (spec.bits_per_sample.saturating_sub(1))) as f32;
            reader
                .samples::<i32>()
                .map(|sample| sample.map(|value| value as f32 / scale))
                .collect::<Result<_, _>>()
        }
    }
    .map_err(unreadable)?;
    let mono: Vec<f32> = interleaved.chunks(channels).map(|frame| frame[0]).collect();
    let rate = i32::try_from(spec.sample_rate).unwrap_or(SAMPLE_RATE);
    let mut audio = if rate == SAMPLE_RATE {
        mono
    } else {
        LinearResample::for_rates(rate, SAMPLE_RATE)
            .ok_or_else(|| SpeechError::Runtime(format!("reference voice at {rate} Hz")))?
            .resample(&mono, true)
    };
    audio.truncate(MAX_REFERENCE_SECONDS * SAMPLE_RATE as usize);
    Ok(audio)
}
