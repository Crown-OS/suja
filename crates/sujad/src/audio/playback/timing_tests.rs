use super::*;
use std::time::Instant;

#[test]
fn cancelled_turns_and_variable_quantum() {
    let (mut producer, samples) = RingBuffer::new(256);
    let shared = Arc::new(Shared::default());
    let control = PlaybackControl {
        shared: shared.clone(),
    };
    let mut sink = RealtimeState {
        samples,
        shared: shared.clone(),
    };
    let mut times = Vec::new();
    let mut output = [[0; SAMPLE_BYTES]; 128];
    for turn in 1..=10000 {
        control.select(turn);
        assert_eq!(control.first_playback(turn), None);
        assert!(queue_samples(&mut producer, &shared, turn, &[1.; 128]));
        let quantum = 1 + (turn as usize % 64);
        sink.fill(&mut output[..quantum]);
        let stamp = control.first_playback(turn);
        assert!(stamp.is_some());
        sink.fill(&mut output[..1]);
        assert_eq!(stamp, control.first_playback(turn));
        let start = Instant::now();
        control.select(0);
        sink.fill(&mut output);
        times.push(start.elapsed());
        assert!(output.iter().all(|frame| *frame == [0; SAMPLE_BYTES]));
        assert!(control.drained());
    }
    times.sort_unstable();
    eprintln!(
        "cancel to empty callback p50 {:?} p99 {:?}",
        times.get(5000),
        times.get(9900)
    );
}

#[test]
#[ignore = "private PipeWire and Pocket TTS"]
fn pocket_to_pipewire() -> anyhow::Result<()> {
    use suja_speech::{Synthesizer, TtsBackend, TtsOptions, tts::PocketSynthesizer};
    let runtime = std::env::var("SUJA_TEST_RUNTIME")?;
    anyhow::ensure!(runtime == std::env::var("XDG_RUNTIME_DIR")? && runtime.starts_with("/tmp/"));
    let directory = std::path::PathBuf::from(std::env::var("SUJA_LIVE_POCKET_DIR")?);
    let mut voice = PocketSynthesizer::new(&TtsOptions {
        model_dir: directory.clone(),
        backend: TtsBackend::Pocket {
            reference_voice: directory.join("test_wavs/bria.wav"),
        },
        threads: 4,
        speed: 1.0,
    })?;
    let mut player = Player::start(voice.sample_rate() as u32)?;
    let control = player.control();
    for turn in 1..=5 {
        control.select(turn);
        let start = Instant::now();
        let mut pcm = None;
        voice.stream(
            "Terminal line two says could not compile example.",
            || true,
            |samples| {
                pcm.get_or_insert_with(Instant::now);
                player.enqueue(turn, samples)
            },
        )?;
        while !control.drained() && start.elapsed() < Duration::from_secs(8) {
            thread::sleep(Duration::from_millis(2));
        }
        anyhow::ensure!(control.drained());
        let first = control.first_playback(turn).context("no callback")?;
        let produced = pcm.context("no PCM")?;
        anyhow::ensure!(first >= produced);
        eprintln!(
            "pcm {:?} callback {:?} drain {:?}",
            produced - start,
            first - start,
            start.elapsed()
        );
    }
    Ok(())
}
