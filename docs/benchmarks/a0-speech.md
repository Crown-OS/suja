# A0.1 · Pocket TTS baseline

Suja 44963ab with the added live speech tests, 20 December 2026. AMD Ryzen 7 7840HS, four synthesis threads, Linux x86_64, Rust 1.100.0 release profile, ONNX Runtime 1.29.0 CPU, sherpa-onnx Pocket TTS int8 2026-01-26, Bria, 24 kHz. Nemotron streaming English 0.6B with 160 ms chunks provided the recognition check.

The test ran under a nested Crownpositor with an isolated runtime directory. The component tests used in-memory PCM. They did not measure PipeWire, microphone, speaker latency or visual context.

## Paired synthesis test

Run the [live speech tests](../../crates/suja-speech/tests/live_speech.rs) with the documented model variables and `cargo test --release -p suja-speech --test live_speech -- --ignored --test-threads=1 --nocapture` from Suja. After one warm-up, alternate case order over five trials. Measure the first callback containing samples above −40 dBFS and completion of all synthesis calls. Reprocess the resulting audio through Nemotron.

| Delivery | First speech chunk in ms | Median total synthesis | Round-trip word error rate |
|---|---|---:|---:|
| Whole sentence | 732, 682, 712, 700, 752 | 796 ms | 0% |
| Two clauses | 275, 275, 292, 298, 291 | 948 ms | 9.1% |

The medians to the first speech chunk were 712 ms and 291 ms. Neither case clipped. This is one repeated sentence. The score cannot identify whether the synthesizer or recognizer caused the word error.

## Independent tests

Claude Code Opus 5.5 supplied three separate integration tests. All passed alongside 25 unit and five live speech tests. [Independent test source](a0-pocket-independent.rs) can be run as a temporary integration test in `suja/crates/suja-speech/tests/live_pocket_cancellation.rs`. Use the command in its header. [Model checksums](a0-pocket.sha256) identify the local artifacts.

- On a long passage the median first callback came after 1,560 ms. The numeric passage took 1,567 ms. Streamed samples matched the returned audio.
- The first-chunk cancellation test took a median 1,487 ms from entry to return. Only 26 microseconds elapsed after the callback asked to stop. Canceling after chunks two and seven also stopped callbacks.
- Numeric speech recovered after single and repeated cancellations. The separate Suja regression test checked exact recovery on a fixed utterance.

## Decision

Keep the original text intact. Measure incremental latent decoding and immediate playback enqueue against this baseline. Check speech quality, time to the first callback and actual device output independently. The first callback is too late to serve as the only cancellation checkpoint for long passages.
