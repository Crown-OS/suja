//! Compare decisions on the same stream. Do not activate a microphone or an action.
use super::*;

const FRAMES_PER_MS: usize = 16;
const STEP: usize = 320;

fn audio(model: &mut PocketSynthesizer, text: &str) -> Result<Vec<f32>> {
    let pcm = model.synthesize(text, Box::new(|_| true))?;
    let mut convert = Resampler::new(pcm.sample_rate, SPEECH_SAMPLE_RATE)?;
    let mut clip = convert.process(&pcm.samples);
    clip.extend(convert.flush());
    let first = clip
        .iter()
        .position(|s| s.abs() > 0.01)
        .context("no speech")?;
    let end = clip
        .iter()
        .rposition(|s| s.abs() > 0.01)
        .context("no speech")?;
    Ok(clip[first..=end].to_vec())
}

fn mix(first: &[f32], second: &[f32], gap: usize, snr: f32, mut seed: u32) -> (Vec<f32>, usize) {
    let mut stream = vec![0.0; 300 * FRAMES_PER_MS];
    stream.extend(first);
    stream.resize(stream.len() + gap * FRAMES_PER_MS, 0.0);
    stream.extend(second);
    let end = stream.len();
    stream.resize(end + 3000 * FRAMES_PER_MS, 0.0);
    let power = stream.iter().map(|s| s * s).sum::<f32>() / (first.len() + second.len()) as f32;
    let amplitude = (3.0 * power).sqrt() * 10_f32.powf(-snr / 20.0);
    for value in &mut stream {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        *value += amplitude * (2.0 * seed as f32 / u32::MAX as f32 - 1.0);
    }
    (stream, end)
}

#[derive(Default)]
struct Score {
    early: usize,
    missed: usize,
    latency: Vec<usize>,
}

impl Score {
    fn record(&mut self, decision: Option<usize>, end: usize) {
        match decision {
            None => self.missed += 1,
            Some(at) if at < end => self.early += 1,
            Some(at) => self.latency.push((at - end) / FRAMES_PER_MS),
        }
    }
}

#[test]
#[ignore = "offline two-voice Pocket, Silero and Nemotron benchmark"]
fn pauses_and_corrections() -> Result<()> {
    let mut recognizer = Recognizer::load(&RecognizerOptions::default())?;
    let mut vad = Vad::new(&path_from("SUJA_LIVE_VAD_MODEL")?, VadOptions::default())?;
    let mut scores = [Score::default(), Score::default(), Score::default()];
    let directory = path_from("SUJA_LIVE_POCKET_DIR")?;
    let mut total = 0;
    for voice in ["bria", "loona"] {
        let mut synth = PocketSynthesizer::new(&TtsOptions {
            model_dir: directory.clone(),
            backend: TtsBackend::Pocket {
                reference_voice: directory.join(format!("test_wavs/{voice}.wav")),
            },
            threads: 4,
            speed: 1.0,
        })?;
        for (lead, tail) in [
            ("I want to", "check the current branch."),
            ("Schedule it for Friday.", "No, I mean Saturday."),
            ("Set the volume to", "forty percent."),
            ("Check the build and", "tell me which test failed."),
            ("Yes, that sounds good.", "Wait, cancel that."),
        ] {
            let first = audio(&mut synth, lead)?;
            let second = audio(&mut synth, tail)?;
            for gap in [250, 500, 1000, 1500] {
                for snr in [20.0, 10.0, 5.0] {
                    total += 1;
                    let (stream, end) = mix(&first, &second, gap, snr, total);
                    let mut transcription = recognizer.transcription();
                    vad.reset()?;
                    let mut latest = String::new();
                    let mut pending = None;
                    let mut choices = [None; 3];
                    for (index, chunk) in stream.chunks(STEP).enumerate() {
                        let now = (index + 1) * STEP;
                        for SttEvent::Partial(text) in transcription.feed(chunk)? {
                            latest = text;
                        }
                        for event in vad.accept(chunk)? {
                            match event {
                                VadEvent::SpeechStart => pending = None,
                                VadEvent::SpeechEnd { .. } => pending = Some(now),
                            }
                        }
                        if let Some(at) = pending {
                            let tail = latest
                                .split_whitespace()
                                .last()
                                .unwrap_or("")
                                .to_ascii_lowercase();
                            let hold = matches!(
                                tail.as_str(),
                                "" | "and" | "to" | "or" | "um" | "the" | "for"
                            );
                            for (choice, delay) in
                                choices
                                    .iter_mut()
                                    .zip([0, 1500, if hold { 1500 } else { 250 }])
                            {
                                if choice.is_none() && now - at >= delay * FRAMES_PER_MS {
                                    *choice = Some(now);
                                }
                            }
                        }
                    }
                    transcription.finish()?;
                    for (score, choice) in scores.iter_mut().zip(choices) {
                        score.record(choice, end);
                    }
                }
            }
        }
    }
    for (name, mut score) in ["silero", "long-hold", "partial"].into_iter().zip(scores) {
        score.latency.sort_unstable();
        let count = score.latency.len();
        eprintln!(
            "{name} n={total} early={} missed={} p50_ms={:?} p95_ms={:?}",
            score.early,
            score.missed,
            score.latency.get(count / 2),
            score.latency.get(count * 95 / 100)
        );
        assert_eq!(score.early + score.missed + count, total as usize);
        assert!(count > 0);
    }
    Ok(())
}
