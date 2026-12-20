use std::io::Cursor;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use anyhow::{Context, Result};
use pipewire as pw;
use pw::properties::properties;
use pw::spa::param::ParamType;
use pw::spa::param::audio::{AudioFormat, AudioInfoRaw};
use pw::spa::pod::serialize::PodSerializer;
use pw::spa::pod::{Object, Pod, Value};
use pw::spa::utils::{Direction, SpaTypes};
use pw::stream::{StreamFlags, StreamRc};
use rtrb::{Consumer, Producer, RingBuffer};

const STREAM_NAME: &str = "suja";
const SAMPLE_BYTES: usize = size_of::<f32>();
const RING_MILLIS: usize = 1600;
type Sample = (u64, f32);

pub struct Player {
    producer: Producer<Sample>,
    shared: Arc<Shared>,
    commands: pw::channel::Sender<StreamCommand>,
    thread: Option<JoinHandle<()>>,
}

#[derive(Clone)]
pub struct PlaybackControl {
    shared: Arc<Shared>,
}

impl PlaybackControl {
    pub fn select(&self, turn: u64) {
        self.shared.turn.store(turn, Ordering::Release);
    }

    pub fn accepts(&self, turn: u64) -> bool {
        self.shared.turn.load(Ordering::Acquire) == turn
    }

    pub fn first_playback(&self, turn: u64) -> Option<std::time::Instant> {
        self.shared.first.get(turn)
    }

    pub fn drained(&self) -> bool {
        self.shared.queued.load(Ordering::Acquire) == 0
    }
}

#[derive(Default)]
struct Shared {
    turn: AtomicU64,
    queued: AtomicUsize,
    first: super::stamp::FirstPlayback,
}

struct RealtimeState {
    samples: Consumer<Sample>,
    shared: Arc<Shared>,
}

#[derive(Clone, Copy)]
enum StreamCommand {
    Quit,
}

impl Player {
    pub fn start(sample_rate: u32) -> Result<Self> {
        let (producer, consumer) = RingBuffer::new(sample_rate as usize * RING_MILLIS / 1000);
        let shared = Arc::new(Shared::default());
        let (commands, command_receiver) = pw::channel::channel();
        let (ready_sender, ready) = std::sync::mpsc::sync_channel(1);
        let state = RealtimeState {
            samples: consumer,
            shared: shared.clone(),
        };
        let thread = thread::Builder::new()
            .name("suja-playback".into())
            .spawn(move || {
                if let Err(error) = run_loop(state, sample_rate, command_receiver, &ready_sender) {
                    let _ = ready_sender.send(Err(error));
                }
            })?;
        ready
            .recv()
            .context("playback thread exited")?
            .context("open pipewire playback")?;
        Ok(Self {
            producer,
            shared,
            commands,
            thread: Some(thread),
        })
    }

    pub fn enqueue(&mut self, turn: u64, samples: &[f32]) -> bool {
        queue_samples(&mut self.producer, &self.shared, turn, samples)
    }

    pub fn control(&self) -> PlaybackControl {
        PlaybackControl {
            shared: self.shared.clone(),
        }
    }
}

fn queue_samples(
    producer: &mut Producer<Sample>,
    shared: &Shared,
    turn: u64,
    mut samples: &[f32],
) -> bool {
    let mut progress = std::time::Instant::now();
    while !samples.is_empty() {
        if shared.turn.load(Ordering::Acquire) != turn
            || progress.elapsed() > Duration::from_secs(2)
        {
            return false;
        }
        let count = producer.slots().min(samples.len());
        if count == 0 {
            thread::sleep(Duration::from_millis(2));
            continue;
        }
        let Ok(chunk) = producer.write_chunk_uninit(count) else {
            return false;
        };
        // Publish the count before the consumer can see and subtract these samples.
        shared.queued.fetch_add(count, Ordering::AcqRel);
        chunk.fill_from_iter(samples[..count].iter().map(|&sample| (turn, sample)));
        samples = &samples[count..];
        progress = std::time::Instant::now();
    }
    true
}

impl Drop for Player {
    fn drop(&mut self) {
        let _ = self.commands.send(StreamCommand::Quit);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run_loop(
    state: RealtimeState,
    sample_rate: u32,
    commands: pw::channel::Receiver<StreamCommand>,
    ready: &std::sync::mpsc::SyncSender<Result<(), pw::Error>>,
) -> Result<(), pw::Error> {
    pw::init();
    let main_loop = pw::main_loop::MainLoopRc::new(None)?;
    let context = pw::context::ContextRc::new(&main_loop, None)?;
    let core = context.connect_rc(None)?;
    let stream = StreamRc::new(
        core,
        STREAM_NAME,
        properties! {
            *pw::keys::MEDIA_TYPE => "Audio",
            *pw::keys::MEDIA_CATEGORY => "Playback",
            *pw::keys::MEDIA_ROLE => "Communication",
            *pw::keys::NODE_NAME => STREAM_NAME,
        },
    )?;
    let _listener = stream
        .add_local_listener_with_user_data(state)
        .process(fill_buffer)
        .register()?;
    let format = format_pod(sample_rate)?;
    let mut parameters = [Pod::from_bytes(&format).ok_or(pw::Error::CreationFailed)?];
    stream.connect(
        Direction::Output,
        None,
        StreamFlags::AUTOCONNECT | StreamFlags::MAP_BUFFERS | StreamFlags::RT_PROCESS,
        &mut parameters,
    )?;
    let _commands = commands.attach(main_loop.loop_(), {
        let main_loop = main_loop.clone();
        move |StreamCommand::Quit| main_loop.quit()
    });
    let _ = ready.send(Ok(()));
    main_loop.run();
    Ok(())
}

fn fill_buffer(stream: &pw::stream::Stream, state: &mut RealtimeState) {
    let Some(mut buffer) = stream.dequeue_buffer() else {
        return;
    };
    let requested = usize::try_from(buffer.requested()).unwrap_or_default();
    let Some(data) = buffer.datas_mut().first_mut() else {
        return;
    };
    let frames = data.data().map_or(0, |bytes| {
        let (slots, _) = bytes.as_chunks_mut::<SAMPLE_BYTES>();
        let frames = match requested {
            0 => slots.len(),
            requested => requested.min(slots.len()),
        };
        state.fill(&mut slots[..frames]);
        frames
    });
    let chunk = data.chunk_mut();
    *chunk.offset_mut() = 0;
    *chunk.stride_mut() = SAMPLE_BYTES as i32;
    *chunk.size_mut() = u32::try_from(frames * SAMPLE_BYTES).unwrap_or_default();
}

impl RealtimeState {
    fn fill(&mut self, output: &mut [[u8; SAMPLE_BYTES]]) {
        if output.is_empty() {
            return;
        }
        let selected = self.shared.turn.load(Ordering::Acquire);
        let available = self.samples.slots();
        let mut written = 0;
        if let Ok(chunk) = self.samples.read_chunk(available) {
            let mut consumed = 0;
            for (turn, sample) in chunk {
                consumed += 1;
                if turn == selected && turn != 0 {
                    output[written] = sample.to_le_bytes();
                    written += 1;
                    if written == output.len() {
                        break;
                    }
                }
            }
            if self.shared.turn.load(Ordering::Acquire) != selected {
                written = 0;
            }
            if written > 0 {
                self.shared.first.record(selected);
            }
            output[written..].fill([0; SAMPLE_BYTES]);
            self.shared.queued.fetch_sub(consumed, Ordering::AcqRel);
            return;
        }
        output[written..].fill([0; SAMPLE_BYTES]);
    }
}

fn format_pod(sample_rate: u32) -> Result<Vec<u8>, pw::Error> {
    let mut info = AudioInfoRaw::new();
    info.set_format(AudioFormat::F32LE);
    info.set_rate(sample_rate);
    info.set_channels(1);
    let mut position = [0; pw::spa::sys::SPA_AUDIO_MAX_CHANNELS as usize];
    position[0] = pw::spa::sys::SPA_AUDIO_CHANNEL_MONO;
    info.set_position(position);
    let object = Object {
        type_: SpaTypes::ObjectParamFormat.as_raw(),
        id: ParamType::EnumFormat.as_raw(),
        properties: info.into(),
    };
    PodSerializer::serialize(Cursor::new(Vec::new()), &Value::Object(object))
        .map(|(cursor, _)| cursor.into_inner())
        .map_err(|_| pw::Error::CreationFailed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interrupted_audio_cannot_displace_the_next_turn() {
        let (mut producer, samples) = RingBuffer::new(8);
        let shared = Arc::new(Shared::default());
        let mut sink = RealtimeState {
            samples,
            shared: shared.clone(),
        };
        shared.turn.store(1, Ordering::Release);
        assert!(queue_samples(&mut producer, &shared, 1, &[1., 2., 3., 4.]));
        let mut output = [[0; SAMPLE_BYTES]; 2];
        sink.fill(&mut output);
        assert_eq!(output.map(f32::from_le_bytes), [1., 2.]);
        shared.turn.store(2, Ordering::Release);
        assert!(!queue_samples(&mut producer, &shared, 1, &[5.]));
        assert!(queue_samples(&mut producer, &shared, 2, &[6., 7., 8.]));
        sink.fill(&mut output);
        assert_eq!(output.map(f32::from_le_bytes), [6., 7.]);
        sink.fill(&mut output);
        assert_eq!(output.map(f32::from_le_bytes), [8., 0.]);
        assert_eq!(shared.queued.load(Ordering::Acquire), 0);
    }

    #[test]
    fn cancellation_unblocks_a_saturated_queue() {
        let (mut producer, samples) = RingBuffer::new(4);
        let shared = Arc::new(Shared::default());
        shared.turn.store(1, Ordering::Release);
        assert!(queue_samples(&mut producer, &shared, 1, &[1.; 4]));
        let mut sink = RealtimeState {
            samples,
            shared: shared.clone(),
        };
        thread::scope(|scope| {
            let blocked = scope.spawn(|| queue_samples(&mut producer, &shared, 1, &[2.]));
            thread::sleep(Duration::from_millis(10));
            let cancel = std::time::Instant::now();
            shared.turn.store(0, Ordering::Release);
            assert!(matches!(blocked.join(), Ok(false)));
            assert!(cancel.elapsed() < Duration::from_millis(150));
        });
        let mut output = [[255; SAMPLE_BYTES]; 4];
        sink.fill(&mut output);
        assert_eq!(output.map(f32::from_le_bytes), [0.; 4]);
        assert_eq!(shared.queued.load(Ordering::Acquire), 0);
    }
}

#[cfg(test)]
mod timing_tests;
