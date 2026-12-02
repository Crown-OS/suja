use anyhow::{Context, Result};
use suja_speech::{Recognizer, RecognizerOptions, Resampler, SPEECH_SAMPLE_RATE, SttEvent};

fn main() -> Result<()> {
    let wav = std::env::args().nth(1).context("usage: transcribe <wav>")?;
    let mut reader = hound::WavReader::open(&wav)?;
    let spec = reader.spec();
    let samples: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Int => reader
            .samples::<i16>()
            .map(|s| s.map(|v| f32::from(v) / f32::from(i16::MAX)))
            .collect::<Result<_, _>>()?,
        hound::SampleFormat::Float => reader.samples::<f32>().collect::<Result<_, _>>()?,
    };
    let mut resampler = Resampler::new(spec.sample_rate as i32, SPEECH_SAMPLE_RATE)?;
    let mut audio = resampler.process(&samples);
    audio.extend(resampler.flush());
    let mut recognizer = Recognizer::load(&RecognizerOptions::default())?;
    let mut transcription = recognizer.transcription();
    for pass in 1..=2 {
        let started = std::time::Instant::now();
        let mut partials = 0usize;
        for chunk in audio.chunks(160) {
            for SttEvent::Partial(text) in transcription.feed(chunk)? {
                partials += 1;
                eprint!("\r{text:<80}");
            }
        }
        let text = transcription.finish()?;
        eprintln!(
            "\npass {pass}: {text:?} ({partials} partials, {:?} for {:.2}s of audio)",
            started.elapsed(),
            audio.len() as f32 / SPEECH_SAMPLE_RATE as f32
        );
    }
    Ok(())
}
