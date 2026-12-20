
//! Complementary Pocket TTS benchmarks: early cancellation latency, stream consistency and
//! recovery after cancellation on numeric text, each preceded by a build diagnostic.
//!
//! ```sh
//! SUJA_LIVE_POCKET_DIR=/path/sherpa-onnx-pocket-tts-int8-2026-01-26 \
//! cargo test --release -p suja-speech --test live_pocket_cancellation \
//!     -- --ignored --test-threads=1 --nocapture
//! ```
//!
//! Every figure goes to stderr with a `[tag]` prefix. Latencies from a debug build are
//! reported but flagged as not representative.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, ensure};
use suja_speech::tts::PocketSynthesizer;
use suja_speech::{Synthesizer, TtsBackend, TtsOptions};

const THREADS: i32 = 4;
const REPEATS: usize = 3;
const WARM_UP: &str = "Warming up the voice.";
const LONG: &str = "The lighthouse keeper climbed the narrow stairs every evening, counting each step \
     as the wind pushed against the old stone walls. From the top he could see the fishing boats \
     returning to the harbor, their lanterns swaying slowly over the dark water. When the last boat \
     was safely tied to the pier, he lit the great lamp and sat down to write in his journal.";
const NUMBERS: &str = "Order 4521 shipped on March 3, 2027 at 9:45, with 12 boxes weighing 38.6 \
     kilograms, for a total of $1,299.99.";

fn pocket_dir() -> Result<PathBuf> {
    let directory = std::env::var_os("SUJA_LIVE_POCKET_DIR")
        .map(PathBuf::from)
        .context("set SUJA_LIVE_POCKET_DIR to the sherpa-onnx Pocket TTS model directory")?;
    ensure!(
        directory.is_dir(),
        "SUJA_LIVE_POCKET_DIR={} is not a directory",
        directory.display()
    );
    Ok(directory)
}

fn diagnostic(directory: &Path, rate: i32) {
    let profile = if cfg!(debug_assertions) {
        "debug (latency figures are NOT representative, rerun with --release)"
    } else {
        "release"
    };
    let cores = std::thread::available_parallelism().map_or(0, |cores| cores.get());
    eprintln!(
        "[build] profile {profile}, {}-{}, {cores} cores, {THREADS} threads, {rate} Hz, model {}",
        std::env::consts::OS,
        std::env::consts::ARCH,
        directory.display()
    );
}

fn synthesizer() -> Result<PocketSynthesizer> {
    let directory = pocket_dir()?;
    let reference_voice = directory.join("test_wavs/bria.wav");
    ensure!(
        reference_voice.is_file(),
        "missing reference voice {}",
        reference_voice.display()
    );
    let synthesizer = PocketSynthesizer::new(&TtsOptions {
        model_dir: directory.clone(),
        backend: TtsBackend::Pocket { reference_voice },
        threads: THREADS,
        speed: 1.0,
    })
    .with_context(|| format!("load Pocket TTS from {}", directory.display()))?;
    let rate = synthesizer.sample_rate();
    diagnostic(&directory, rate);
    ensure!(rate > 0, "the synthesizer reports a sample rate of {rate} Hz");
    Ok(synthesizer)
}

#[derive(Default)]
struct Trace {
    arrivals: Vec<Duration>,
    sizes: Vec<usize>,
    samples: Vec<f32>,
    stopped_at: Option<Instant>,
    calls_after_stop: usize,
}

struct Run {
    trace: Trace,
    outcome: std::result::Result<(Vec<f32>, i32), String>,
    elapsed: Duration,
    returned_at: Instant,
}

impl Run {
    fn first_chunk(&self) -> Option<Duration> {
        self.trace.arrivals.first().copied()
    }

    fn cancel_latency(&self) -> Option<Duration> {
        self.trace
            .stopped_at
            .map(|stopped| self.returned_at.saturating_duration_since(stopped))
    }

    fn completed(&self, label: &str) -> Result<(&[f32], i32)> {
        match &self.outcome {
            Ok((samples, rate)) => Ok((samples.as_slice(), *rate)),
            Err(error) => Err(anyhow!("{label}: synthesis failed: {error}")),
        }
    }
}

/// Synthesizes `text`, recording every chunk; asks to stop once `stop_after` chunks arrived.
fn run(synthesizer: &mut impl Synthesizer, text: &str, stop_after: Option<usize>) -> Result<Run> {
    let shared_trace = Arc::new(Mutex::new(Trace::default()));
    let sink_trace = Arc::clone(&shared_trace);
    let started = Instant::now();
    let sink = Box::new(move |chunk: &[f32]| -> bool {
        let Ok(mut trace) = sink_trace.lock() else {
            return false;
        };
        if trace.stopped_at.is_some() {
            trace.calls_after_stop += 1;
            return false;
        }
        trace.arrivals.push(started.elapsed());
        trace.sizes.push(chunk.len());
        trace.samples.extend_from_slice(chunk);
        if stop_after.is_some_and(|limit| trace.sizes.len() >= limit) {
            trace.stopped_at = Some(Instant::now());
            return false;
        }
        true
    });
    let outcome = synthesizer
        .synthesize(text, sink)
        .map(|pcm| (pcm.samples, pcm.sample_rate))
        .map_err(|error| error.to_string());
    let returned_at = Instant::now();
    let elapsed = returned_at.duration_since(started);
    let trace = std::mem::take(
        &mut *shared_trace
            .lock()
            .map_err(|_| anyhow!("the trace lock is poisoned"))?,
    );
    Ok(Run {
        trace,
        outcome,
        elapsed,
        returned_at,
    })
}

fn seconds(samples: usize, rate: i32) -> f64 {
    samples as f64 / f64::from(rate.max(1))
}

fn rms(samples: &[f32]) -> f32 {
    (samples.iter().map(|s| s * s).sum::<f32>() / samples.len().max(1) as f32).sqrt()
}

fn median(mut values: Vec<Duration>) -> Option<Duration> {
    values.sort();
    values.get(values.len() / 2).copied()
}

fn first_mismatch(streamed: &[f32], returned: &[f32]) -> Option<usize> {
    streamed
        .iter()
        .zip(returned)
        .position(|(a, b)| a.to_bits() != b.to_bits())
        .or_else(|| (streamed.len() != returned.len()).then(|| streamed.len().min(returned.len())))
}

/// Total time a real-time player starting at the first chunk would wait for audio.
fn playback_stall(trace: &Trace, rate: i32) -> Duration {
    let Some(&start) = trace.arrivals.first() else {
        return Duration::ZERO;
    };
    let mut delivered = 0usize;
    let mut stall = Duration::ZERO;
    for (&arrival, &size) in trace.arrivals.iter().zip(&trace.sizes) {
        let deadline = start + stall + Duration::from_secs_f64(seconds(delivered, rate));
        if arrival > deadline {
            stall += arrival - deadline;
        }
        delivered += size;
    }
    stall
}

fn max_gap(trace: &Trace) -> Duration {
    trace
        .arrivals
        .windows(2)
        .map(|pair| pair[1].saturating_sub(pair[0]))
        .max()
        .unwrap_or(Duration::ZERO)
}

fn chunk_summary(trace: &Trace, rate: i32) -> String {
    let mut sizes = trace.sizes.clone();
    sizes.sort_unstable();
    let ms = |samples: Option<&usize>| samples.map_or(0.0, |&n| seconds(n, rate) * 1_000.0);
    format!(
        "{} chunks, size min/median/max {:.0}/{:.0}/{:.0} ms, max gap {:?}, stall {:?}",
        sizes.len(),
        ms(sizes.first()),
        ms(sizes.get(sizes.len() / 2)),
        ms(sizes.last()),
        max_gap(trace),
        playback_stall(trace, rate)
    )
}

/// Checks that a completed run streamed exactly what it returned, at the right rate.
fn check_complete(run: &Run, rate: i32, label: &str) -> Result<f64> {
    let (samples, returned_rate) = run.completed(label)?;
    ensure!(
        returned_rate == rate,
        "{label}: returned {returned_rate} Hz, synthesizer reports {rate} Hz"
    );
    ensure!(
        run.trace.calls_after_stop == 0,
        "{label}: {} call(s) after stop",
        run.trace.calls_after_stop
    );
    ensure!(!run.trace.sizes.is_empty(), "{label}: no chunk was streamed");
    if let Some(index) = first_mismatch(&run.trace.samples, samples) {
        return Err(anyhow!(
            "{label}: streamed {} samples, returned {}, first difference at {index}",
            run.trace.samples.len(),
            samples.len()
        ));
    }
    ensure!(
        samples.iter().all(|s| s.is_finite()),
        "{label}: non-finite samples"
    );
    let loudness = rms(samples);
    ensure!(loudness > 0.01, "{label}: RMS {loudness}");
    Ok(seconds(samples.len(), rate))
}

#[test]
#[ignore = "needs SUJA_LIVE_POCKET_DIR and libonnxruntime"]
fn early_cancellation_returns_promptly_and_stops_the_stream() -> Result<()> {
    let mut synthesizer = synthesizer()?;
    let rate = synthesizer.sample_rate();
    check_complete(&run(&mut synthesizer, WARM_UP, None)?, rate, "warm-up")?;

    let full = run(&mut synthesizer, LONG, None)?;
    let full_seconds = check_complete(&full, rate, "full run")?;
    let full_streamed = full.trace.samples.len();
    let chunks = full.trace.sizes.len();
    eprintln!(
        "[cancel] full: {full_seconds:.2} s of audio in {:?} (RTF {:.3}), first chunk {:?}, {}",
        full.elapsed,
        full.elapsed.as_secs_f64() / full_seconds.max(f64::EPSILON),
        full.first_chunk(),
        chunk_summary(&full.trace, rate)
    );
    ensure!(
        chunks >= 4,
        "the full run streamed only {chunks} chunk(s); early cancellation cannot be measured"
    );

    let mut stop_points = vec![1, 2, chunks / 2];
    stop_points.dedup();
    for stop_after in stop_points {
        let mut latencies = Vec::with_capacity(REPEATS);
        let mut totals = Vec::with_capacity(REPEATS);
        for attempt in 1..=REPEATS {
            let cancelled = run(&mut synthesizer, LONG, Some(stop_after))?;
            let label = format!("stop after {stop_after}, attempt {attempt}");
            let latency = cancelled.cancel_latency().with_context(|| {
                format!(
                    "{label}: the sink never asked to stop ({} chunk(s))",
                    cancelled.trace.sizes.len()
                )
            })?;
            ensure!(
                cancelled.trace.calls_after_stop == 0,
                "{label}: the sink was called {} time(s) after returning false",
                cancelled.trace.calls_after_stop
            );
            ensure!(
                cancelled.trace.samples.len() < full_streamed,
                "{label}: streamed {} samples, the full run {full_streamed}",
                cancelled.trace.samples.len()
            );
            ensure!(
                cancelled.elapsed < full.elapsed,
                "{label}: took {:?}, the full run {:?}",
                cancelled.elapsed,
                full.elapsed
            );
            let returned = match &cancelled.outcome {
                Ok((samples, _)) => format!("Ok with {} samples", samples.len()),
                Err(error) => format!("Err({error})"),
            };
            eprintln!(
                "[cancel] {label}: stop→return {latency:?}, total {:?}, streamed {:.2} s, {returned}",
                cancelled.elapsed,
                seconds(cancelled.trace.samples.len(), rate)
            );
            latencies.push(latency);
            totals.push(cancelled.elapsed);
        }
        let latency = median(latencies).context("no cancellation attempt")?;
        let total = median(totals).context("no cancellation attempt")?;
        eprintln!(
            "[cancel] stop after {stop_after}: median stop→return {latency:?}, median total {total:?} \
             ({:.0}% of the full run), full-run max gap {:?}",
            100.0 * total.as_secs_f64() / full.elapsed.as_secs_f64().max(f64::EPSILON),
            max_gap(&full.trace)
        );
        ensure!(
            latency < full.elapsed / 2,
            "stop after {stop_after}: median stop→return {latency:?} against a full run of {:?}",
            full.elapsed
        );
    }
    Ok(())
}

#[test]
#[ignore = "needs SUJA_LIVE_POCKET_DIR and libonnxruntime"]
fn the_stream_matches_the_returned_audio() -> Result<()> {
    let mut synthesizer = synthesizer()?;
    let rate = synthesizer.sample_rate();
    check_complete(&run(&mut synthesizer, WARM_UP, None)?, rate, "warm-up")?;

    for (name, text) in [("long", LONG), ("numbers", NUMBERS)] {
        let mut durations = Vec::with_capacity(REPEATS);
        let mut first_chunks = Vec::with_capacity(REPEATS);
        for attempt in 1..=REPEATS {
            let label = format!("{name}, attempt {attempt}");
            let complete = run(&mut synthesizer, text, None)?;
            let audio = check_complete(&complete, rate, &label)?;
            let (samples, _) = complete.completed(&label)?;
            let peak = samples.iter().fold(0.0_f32, |peak, s| peak.max(s.abs()));
            let clipped = samples.iter().filter(|s| s.abs() >= 1.0).count();
            let empty = complete.trace.sizes.iter().filter(|&&n| n == 0).count();
            eprintln!(
                "[stream] {label}: {audio:.2} s in {:?} (RTF {:.3}), first chunk {:?}, {}, \
                 {empty} empty, peak {peak:.3}, {clipped} clipped, RMS {:.3}",
                complete.elapsed,
                complete.elapsed.as_secs_f64() / audio.max(f64::EPSILON),
                complete.first_chunk(),
                chunk_summary(&complete.trace, rate),
                rms(samples)
            );
            durations.push(audio);
            first_chunks.extend(complete.first_chunk());
        }
        let shortest = durations.iter().copied().fold(f64::INFINITY, f64::min);
        let longest = durations.iter().copied().fold(0.0, f64::max);
        eprintln!(
            "[stream] {name}: duration spread {shortest:.2}–{longest:.2} s, median first chunk {:?}",
            median(first_chunks)
        );
        ensure!(
            longest <= shortest * 1.5,
            "{name}: durations vary from {shortest:.2} to {longest:.2} s across identical requests"
        );
    }
    Ok(())
}

#[test]
#[ignore = "needs SUJA_LIVE_POCKET_DIR and libonnxruntime"]
fn numbers_synthesize_normally_after_a_cancellation() -> Result<()> {
    let mut synthesizer = synthesizer()?;
    let rate = synthesizer.sample_rate();
    check_complete(&run(&mut synthesizer, WARM_UP, None)?, rate, "warm-up")?;

    let mut baseline_durations = Vec::with_capacity(REPEATS);
    let mut baseline_first = Vec::with_capacity(REPEATS);
    for attempt in 1..=REPEATS {
        let baseline = run(&mut synthesizer, NUMBERS, None)?;
        let audio = check_complete(&baseline, rate, &format!("baseline {attempt}"))?;
        eprintln!(
            "[recover] baseline {attempt}: {audio:.2} s in {:?}, first chunk {:?}",
            baseline.elapsed,
            baseline.first_chunk()
        );
        ensure!(
            (2.0..25.0).contains(&audio),
            "baseline {attempt}: {audio:.2} s for {NUMBERS:?}"
        );
        baseline_durations.push(audio);
        baseline_first.extend(baseline.first_chunk());
    }
    let baseline_audio = baseline_durations.iter().sum::<f64>() / baseline_durations.len() as f64;
    let baseline_first = median(baseline_first).context("no baseline first chunk")?;

    // One and two consecutive cancellations, cut at the first chunk and a little later.
    for (cancellations, stop_after) in [(1, 1), (1, 3), (2, 1)] {
        let scenario = format!("{cancellations} cancellation(s) after {stop_after} chunk(s)");
        for _ in 0..cancellations {
            let cancelled = run(&mut synthesizer, LONG, Some(stop_after))?;
            ensure!(
                cancelled.trace.stopped_at.is_some(),
                "{scenario}: the long text streamed only {} chunk(s)",
                cancelled.trace.sizes.len()
            );
            ensure!(
                cancelled.trace.calls_after_stop == 0,
                "{scenario}: {} call(s) after stop",
                cancelled.trace.calls_after_stop
            );
        }
        let recovered = run(&mut synthesizer, NUMBERS, None)?;
        let audio = check_complete(&recovered, rate, &scenario)?;
        let first = recovered
            .first_chunk()
            .with_context(|| format!("{scenario}: no first chunk"))?;
        let ratio = audio / baseline_audio.max(f64::EPSILON);
        eprintln!(
            "[recover] {scenario}: {audio:.2} s ({ratio:.2}× baseline) in {:?}, first chunk {first:?} \
             (baseline {baseline_first:?}), {}",
            recovered.elapsed,
            chunk_summary(&recovered.trace, rate)
        );
        ensure!(
            (0.6..1.6).contains(&ratio),
            "{scenario}: {audio:.2} s against a baseline of {baseline_audio:.2} s"
        );
        ensure!(
            first <= baseline_first * 3 + Duration::from_millis(500),
            "{scenario}: first chunk after {first:?}, baseline {baseline_first:?}"
        );
    }
    Ok(())
}
