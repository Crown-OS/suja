# Local milestone measurements

These results apply to the development laptop in [the speech baseline](a0-speech.md). Claude Code Opus 5.5 proposed adversarial cases. The local runner executed them. No external service received screen or microphone data.

- Pocket TTS delivered its first PCM in 139 ms median for the whole sentence. The earlier baseline took 712 ms. Median total synthesis rose from 796 to 886 ms. The whole sentence had no word errors on the short sample. This measures synthesis before the speaker.
- The disabled visual context service opened no history files on three starts with clean, legacy and locked directories. The socket appeared in 23 to 26 ms.
- Suja exited before loading any model on 20 starts without consent. Median time was 3.05 ms. With consent and a missing local model, the fake remote provider received zero connections. This check covers startup only.
- SQLCipher deletion took 2.58 ms for 1,000 synthetic events, 27.24 ms for 10,000 and 298.69 ms for 100,000. Each size used a fresh database. Run `cargo test -p context-store delete_batches -- --ignored --nocapture`. An injected trigger failure preserved the text and FTS rows. A child process exited during an uncommitted delete. The earlier batch survived the restart and the integrity check passed.
- The focused API took 112 µs median and 192 µs p99 for 10,000 new connections that polled without a read. Set `VCE_BENCH_SOCKET=1` for the on-demand test in api_access. A separate scan of about 4 KiB took 1.02 ms median and 1.14 ms p99 without vault IPC. The nested GTK fixture returned 30 fresh AT-SPI readings at 11.59 ms median and 17.01 ms p95 with a simulated empty vault. The daemon refused the same request when the vault was absent.

All measurements except the speech test used debug builds. Synthetic fixtures do not establish production parity. No live user session was reconfigured.

## Follow-up measurements

### Suja

- Qwen3-4B on CPU answered 5 of 5 development cases. On eight independent synthetic cases it scored 8 of 8 with selected evidence and 0 of 8 with the entire text. See [the test cases and commands](../../eval/context.md). These cases cover Cargo output.
- A simulated context socket returned the same cited line on 100 requests. Median time was 5.24 ms and p95 was 5.39 ms. Focus loss and grant withdrawal suppressed the answer.
- On a private PipeWire null sink, all ten absolute volume changes matched the readback. Median time was 12.89 ms and the maximum was 17.10 ms. For 10,000 pairs of journal writes, the median was 34.6 µs and p99 was 79.5 µs. This excludes a person's time in the confirmation dialog. A device can still change between the last identity check and the PulseAudio command.
- A simulated playback callback ran 10,000 cancellation and buffer-size cases. No old turn reached the output. The median was 812 ns and p99 was 1.16 µs. Across five debug turns with synthesis and a private PipeWire server, the median first PCM time was 291.43 ms. The median first callback time was 293.86 ms. Neither measures audible speaker onset.

### Visual context

- The full nested capture test ran for 166 seconds with an accessibility fixture and simulated OCR and image inference. The scan found no test pixels in 205 database values or 439 changed files. This check covers the fixture and the paths that the test scanned.
- A scoped search with 1,000 competing lines took 7 ms median and 9.35 ms p95. Calendar tests included a 23-hour day, a 25-hour day, a leap day and a year boundary.
- Rebuilding mixed facts after deletion took 2.59 ms on a small fixture. The explicit note stayed. After restart, the store refused the forgotten segment and its vector. On a live replay, deletion removed 11 segments in 9.16 ms. The second client disconnected. Clients can keep information they already received.
- Startup and hourly retention use the same deletion transaction. The one-million-event stress test took 2.82 s after a 3.11 s first run. This is one full-table sample. It exceeds the proposed 200 ms target. Large purges block history requests. A shutdown test found a writer that outlived its owner when another sender stayed open. An explicit end signal now closes it and the regression test checks the committed data.
- SQLCipher creation took 123 ms and a single unlock took 78 ms. Initializing all four daemon connections took 522 ms on one run. A wrong passphrase, a corrupt header, legacy files and a build without SQLCipher blocked access. An isolated signal test measured 0.48 ms p99 to process exit across 100 trials. In the mount namespace, the real compositor stopped and the service exited in 16.2 ms. The database passed its integrity check after unlock. The test replaced Zenity inside the namespace.
- The branch parser passed 200 generated cases. Two hundred scoped history reads took 59.75 ms in total. Rendering 200 reports with 64 readings each took 30.26 ms. The vault fixture alternated 5,000 matching and 5,000 clear responses. The blocked checks took 117 µs median and 193 µs p99. The real CLI with a synthetic replay and simulated vault took 2.85 ms. It withheld names after the vault disconnected.

### Repeat selected checks

Run each group in the corresponding component. Use an isolated session. For the history integration test, build Suja first and set `SUJA_TEST_CLI` to the absolute path of its debug binary. The compositor tests need a nested display and the repository's namespace runner.

```sh
cargo test -p context-store --test private
cargo test -p context-store --test store delete_batches -- --ignored --nocapture
cargo test -p crown-contextd --bin crown-contextd branch_guard -- --include-ignored --nocapture
cargo test -p crown-contextd --bin crown-contextd session_exit_latency -- --ignored --nocapture
cargo test -p crown-contextd --test api_access yesterday_across -- --ignored --nocapture
```

The measurements use different sample sizes and build profiles. Do not add the medians to estimate end-to-end latency.

### Offline turn-taking

Run `cargo test --release -p suja-speech --test live_speech pauses_and_corrections -- --ignored --nocapture` with the model variables from the speech baseline. This experiment used two Pocket voices, five pairs of phrases, 250, 500, 1,000 and 1,500 ms gaps, and additive synthetic noise at 20, 10 and 5 dB SNR. Each policy received the same 20 ms chunks. The end label is the end of the second trimmed clip. Latencies use the audio clock for turns without early decisions.

| Policy | Early decisions out of 120 | Misses | Median delay | p95 delay |
|---|---:|---:|---:|---:|
| Silero baseline | 79 | 0 | 467 ms | 649 ms |
| Silero plus 1,500 ms hold | 4 | 0 | 1,940 ms | 2,114 ms |
| Silero plus partial Nemotron transcript rule | 41 | 0 | 691 ms | 884 ms |

Keep hold-to-talk. The policies have different early-decision rates, so these samples cannot establish which is fastest at a matched error rate. The test has no natural speakers, echo or real background conversations. Test completion indicates that the measurement ran. It does not certify an endpoint detector.

### Services and installation

- A nested GTK window open before private unlock appeared in the database after 1.45 s, including the test reader's unlock. Stopping the compositor closed the daemon in 21.43 ms on that run.
- A private systemd user manager started the packaged on-demand unit. Status succeeded in 263 ms, including polling. No history directory appeared and the inference socket stayed inactive. The legacy service still identified its caller. The inference worker could access its cache. It could not access the state directory, database, key or user bus.
- Offline verification of the existing Pocket, Silero and Qwen files took 2.64 s. In a network namespace, a private copy failed verification on a changed byte, missing file, symbolic link, truncated encoder and damaged archive. The installer checks the [Pocket release](https://github.com/k2-fsa/sherpa-onnx/releases/tag/tts-models), [Silero release](https://github.com/k2-fsa/sherpa-onnx/releases/tag/asr-models) and [pinned Qwen revision](https://huggingface.co/unsloth/Qwen3-4B-Instruct-2507-GGUF/tree/a06e946bb6b655725eafa393f4a9745d460374c9). This is an installer check. It does not protect against changes after verification.

### Offline recognition

The shared ASR loader refused 1,000 missing exports in 2.05 ms and 1,000 malformed exports in 6.11 ms. Neither case created a model hub cache. A release build in a network namespace loaded Nemotron in 5.54 s. It processed the 30 s reference clip with a real-time factor of 0.40 and zero word errors. With 20 ms input frames, feed latency was 2.44 µs median, 64.06 ms p95 and 68.95 ms p99. The process peak was 1,388,912 KiB. The recognizer buffers several input frames before inference. A low average real-time factor does not guarantee a 20 ms processing deadline.

### Spoken question to terminal answer

Run [the isolated replay](../../eval/voice-terminal.sh) from Suja. Set `SUJA_LIVE_POCKET_DIR`, `CROWNDICTATOR_MODEL_DIR` and `VCGE_NESTED_COMPOSITOR` to absolute local paths. The runner needs a Wayland session, GTK 4 with Python bindings, user namespaces, AT-SPI, PipeWire, WirePlumber, pactl and parec.

The runner generates “What failed here?” with Pocket. It feeds 20 ms PCM frames to the real recognizer at wall-clock speed. It uses Suja’s intent check, a new IPC connection, the on-demand daemon, a live GTK terminal fixture, AT-SPI, an empty simulated vault and Suja’s deterministic Cargo citation. Pocket streams the response to a PipeWire null sink. The test checks that three groups of samples reach its monitor and that no history directory appears. It bypasses the hotkey, physical microphone, release tail, daemon orchestration and physical speaker. The model is already loaded for each timed turn. This test cannot establish user-perceived latency.

On the final debug run, the speech models loaded in 3.69 s. The three times from the first generated sample to the first playback callback were 1.391, 1.407 and 1.407 s. From the end of the generated question, they were 271, 287 and 287 ms. The monitor counted three groups with 6.86 s above threshold. The counts verify signal delivery. They do not measure intelligibility.

### Offline history transfer

Run `TRANSFER_ROWS=950000 cargo test --locked -p context-store --test transfer benchmark_transfer -- --ignored --nocapture` in the visual context engine. Use a temporary filesystem with room for the source, copy and rollback journal.

The debug build took 745 ms for 10,000 synthetic rows and 27.94 s for 950,000 rows (1,007,599,616 bytes) on tmpfs. Each figure is one run after the recovery fix. The timer excludes fixture creation. These results do not predict disk speed or durability.

The version 3 test preserved the event payload and checked that the upgraded store blocked a late write into a deleted interval. Other tests covered a crash with uncheckpointed events and deletions, a partial copy, cancellation, an invalid key, recovery with a wrong passphrase and a conflicting new database. A build without SQLCipher rejected transfer.

The nested daemon test killed the process at the retirement prompt. On retry, a passphrase mismatch took 232 ms, refusal took 630 ms and approval took 645 ms. The test used a simulated Zenity dialog in a private mount namespace and synthetic data. The service exited 12.94 ms after compositor shutdown.

## Release limits

Keep the developer profile opt-in. No pilot, ISO change, live installation, physical-device power test or commercial comparison was performed. The tests do not cover migration on a deployed system, forced OS downgrade, physical power loss, exhaustive deletion of previously exported results, or interactive confirmation by a real user. Keep early automatic turn detection, visual reasoning on image crops and multi-step writes disabled.

Merge the shared recognition loader in Crowndictator and the context protocol in the visual context engine before building Suja against remote main branches. Local tests used the sibling workspace patches.

## Regression checks

On 20 December 2026, `just check` resolved all 11 initialized components. Formatting and the locked library, binary and integration suites passed under nested Crownpositor. Suja had 177 passing tests and 16 ignored. Visual context had 455 passing tests and 23 ignored. The counts exclude the separate runs of selected ignored fixtures above. The shared recognition crate passed 22 unit tests and the new local loader integration test. One recognition test was ignored. The IPC dependency still emits an AsyncFd deprecation warning.
