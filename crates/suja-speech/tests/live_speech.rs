//! The speech stages on real models and the ONNX Runtime library of the system:
//!
//! ```sh
//! SUJA_LIVE_VAD_MODEL=/path/silero_vad.onnx \
//! SUJA_LIVE_POCKET_DIR=/path/sherpa-onnx-pocket-tts-int8-2026-01-26 \
//! SUJA_LIVE_PARITY_DIR=~/.cache/crowndictator/models/nemotron-speech-streaming-en-0.6b-160ms/parity \
//! cargo test -p suja-speech --test live_speech -- --ignored --test-threads=1
//! ```
//!
//! The recognition model is the one that `streaming-asr` finds (crowndictator's cache).
#![allow(clippy::expect_used)]

use std::path::PathBuf;

use anyhow::{Context, Result};
use suja_speech::tts::PocketSynthesizer;
use suja_speech::{
    Recognizer, RecognizerOptions, Resampler, SPEECH_SAMPLE_RATE, SttEvent, Synthesizer,
    TtsBackend, TtsOptions, Vad, VadEvent, VadOptions,
};

fn path_from(variable: &str) -> Result<PathBuf> {
    std::env::var_os(variable)
        .map(PathBuf::from)
        .with_context(|| format!("set {variable}"))
}

/// The 16 kHz reference clip of crowndictator and its text.
fn reference_clip() -> Result<(Vec<f32>, String)> {
    let directory = path_from("SUJA_LIVE_PARITY_DIR")?;
    let bytes = std::fs::read(directory.join("audio.f32"))?;
    let audio = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect();
    let reference = std::fs::read_to_string(directory.join("reference.txt"))?;
    Ok((audio, reference))
}

fn word_error_rate(hypothesis: &str, reference: &str) -> f32 {
    let words = |text: &str| -> Vec<String> {
        text.split_whitespace()
            .map(|word| {
                word.trim_matches(|c: char| !c.is_alphanumeric())
                    .to_lowercase()
            })
            .filter(|word| !word.is_empty())
            .collect()
    };
    let (hypothesis, reference) = (words(hypothesis), words(reference));
    let mut previous: Vec<usize> = (0..=hypothesis.len()).collect();
    for (row, reference_word) in reference.iter().enumerate() {
        let mut current = vec![row + 1; hypothesis.len() + 1];
        for (column, hypothesis_word) in hypothesis.iter().enumerate() {
            current[column + 1] = (previous[column]
                + usize::from(reference_word != hypothesis_word))
            .min(previous[column + 1] + 1)
            .min(current[column] + 1);
        }
        previous = current;
    }
    previous[hypothesis.len()] as f32 / reference.len().max(1) as f32
}

fn transcribe(audio: &[f32]) -> Result<(String, usize)> {
    let mut recognizer = Recognizer::load(&RecognizerOptions::default())?;
    let mut transcription = recognizer.transcription();
    let mut partials = 0;
    for chunk in audio.chunks(1_600) {
        for SttEvent::Partial(_) in transcription.feed(chunk)? {
            partials += 1;
        }
    }
    Ok((transcription.finish()?, partials))
}

#[test]
#[ignore = "needs SUJA_LIVE_VAD_MODEL, SUJA_LIVE_PARITY_DIR and libonnxruntime"]
fn the_vad_finds_the_speech_between_two_silences() -> Result<()> {
    let (clip, _) = reference_clip()?;
    let rate = SPEECH_SAMPLE_RATE as usize;
    let mut audio = vec![0.0; rate];
    audio.extend(&clip);
    audio.extend(vec![0.0; rate * 3 / 2]);
    let mut vad = Vad::new(&path_from("SUJA_LIVE_VAD_MODEL")?, VadOptions::default())?;
    let mut events = Vec::new();
    for chunk in audio.chunks(480) {
        events.extend(vad.accept(chunk)?);
    }
    events.extend(vad.flush());
    let segments: Vec<usize> = events
        .iter()
        .filter_map(|event| match event {
            VadEvent::SpeechEnd { samples } => Some(samples.len()),
            VadEvent::SpeechStart => None,
        })
        .collect();
    eprintln!("{} events, segments {segments:?}", events.len());
    assert_eq!(events.first(), Some(&VadEvent::SpeechStart));
    let speech: usize = segments.iter().sum();
    assert!(
        speech > clip.len() * 3 / 4,
        "{speech} of {} samples",
        clip.len()
    );
    assert!(speech < clip.len() + rate, "{speech} samples");
    Ok(())
}

#[test]
#[ignore = "needs SUJA_LIVE_PARITY_DIR, the crowndictator model and libonnxruntime"]
fn the_reference_clip_is_recognized() -> Result<()> {
    let (clip, reference) = reference_clip()?;
    let (text, partials) = transcribe(&clip)?;
    let error_rate = word_error_rate(&text, &reference);
    eprintln!("{partials} partials, WER {error_rate:.3}\n{text}");
    assert!(partials > 3);
    assert!(error_rate <= 0.08, "WER {error_rate} against {reference:?}");
    Ok(())
}

#[test]
#[ignore = "needs SUJA_LIVE_POCKET_DIR, the crowndictator model and libonnxruntime"]
fn spoken_text_comes_back_from_the_recognizer() -> Result<()> {
    const SENTENCE: &str = "The quick brown fox jumps over the lazy dog near the river bank.";
    let directory = path_from("SUJA_LIVE_POCKET_DIR")?;
    let mut synthesizer = PocketSynthesizer::new(&TtsOptions {
        model_dir: directory.clone(),
        backend: TtsBackend::Pocket {
            reference_voice: directory.join("test_wavs/bria.wav"),
        },
        threads: 4,
        speed: 1.0,
    })?;
    let started = std::time::Instant::now();
    let first_chunk = std::sync::Arc::new(std::sync::Mutex::new(None));
    let first = first_chunk.clone();
    let pcm = synthesizer.synthesize(
        SENTENCE,
        Box::new(move |_: &[f32]| {
            if let Ok(mut first) = first.lock() {
                first.get_or_insert(started.elapsed());
            }
            true
        }),
    )?;
    let seconds = pcm.samples.len() as f32 / pcm.sample_rate as f32;
    let loudness =
        (pcm.samples.iter().map(|s| s * s).sum::<f32>() / pcm.samples.len().max(1) as f32).sqrt();
    eprintln!(
        "{seconds:.2} s of audio in {:?}, first chunk after {:?}, RMS {loudness:.3}",
        started.elapsed(),
        first_chunk.lock().ok().and_then(|first| *first)
    );
    if let Some(output) = std::env::var_os("SUJA_LIVE_OUTPUT_WAV") {
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: pcm.sample_rate as u32,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        };
        let mut writer = hound::WavWriter::create(output, spec)?;
        for sample in &pcm.samples {
            writer.write_sample(*sample)?;
        }
        writer.finalize()?;
    }
    assert!((2.0..10.0).contains(&seconds), "{seconds} s");
    assert!(loudness > 0.01, "RMS {loudness}");

    let mut resampler = Resampler::new(pcm.sample_rate, SPEECH_SAMPLE_RATE)?;
    let mut audio = resampler.process(&pcm.samples);
    audio.extend(resampler.flush());
    let (text, _) = transcribe(&audio)?;
    let error_rate = word_error_rate(&text, SENTENCE);
    eprintln!("heard {text:?}, WER {error_rate:.3}");
    assert!(error_rate <= 0.2, "WER {error_rate}: {text:?}");
    Ok(())
}
