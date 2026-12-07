use std::io::Cursor;

use base64::{Engine, engine::general_purpose::STANDARD};
use hound::{SampleFormat, WavSpec, WavWriter};
use suja_model::{AudioInput, ModelError};

pub fn encode_wav(audio: &AudioInput) -> Result<String, ModelError> {
    let mut bytes = Vec::new();
    let spec = WavSpec {
        channels: 1,
        sample_rate: audio.sample_rate,
        bits_per_sample: 16,
        sample_format: SampleFormat::Int,
    };
    let error = |error: hound::Error| ModelError::Runtime(error.to_string());
    let mut writer = WavWriter::new(Cursor::new(&mut bytes), spec).map_err(error)?;
    for sample in &audio.samples {
        let pcm = (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)).round() as i16;
        writer.write_sample(pcm).map_err(error)?;
    }
    writer.finalize().map_err(error)?;
    Ok(STANDARD.encode(bytes))
}
