# Suja voice interaction

Keep hotkey release as the end of a request. First test whether Suja performs the correct desktop action and stops promptly on cancel. Evaluate automatic turn detection in replay before it can trigger tools. [Suja's README](https://github.com/Crown-OS/suja/blob/2f4cc2fc62758870a8d7cdc32c5fd07e53857aeb/README.md) describes the local speech pipeline, optional audio input, tool loop and CLI. The checks below are proposals. No Suja measurements are reported here.

## What to test first

- **Task success.** In [VoiceBench, Table 3](https://arxiv.org/pdf/2410.17196#page=5), both transcription pipelines beat the open end-to-end models tested by over 20 points on spoken instructions. Model sizes differed and this score does not measure desktop actions. Compare transcript alone with transcript plus audio on the same requests where supported. Keep the model and desktop context fixed.
- **Tool arguments and corrections.** In [VoiceAgentBench, Tables 2–3](https://arxiv.org/pdf/2510.07978#page=7), Whisper v3 with Llama 3 70B scored 60.6 on average in English and 39.2 across the Indic subset on the authors' parameter filling metric. Only Hindi had multilingual multi-turn results. Report each supported language separately. Test “set a timer for fifteen … no, fifty minutes” and check that exactly one timer lasts 3,000 seconds.
- **End state.** [VAmoS Bench, §4](https://arxiv.org/pdf/2607.27453#page=7) found 52.2% completion for complex calls against 63.1% overall. Hosted service failures affected the figures. Test a dependent sequence such as opening a fixture note and editing its title. Check the target file, contents and unchanged neighboring files even if the spoken reply claims success.

## Pauses and interruptions

These studies concern automatic decisions. Their latency figures do not predict Suja's response time.

- [Full-Duplex-Bench, §V](https://arxiv.org/pdf/2503.04721#page=6) found more premature takeovers by Moshi and dGSLM than Freeze-Omni on speaker pauses. The systems differed in several ways. Insert pauses of 250, 750 and 1,500 ms before the corrected number while the key stays down. Require zero early tool calls.
- [Turn-Taking Prediction, Tables 3–4](https://arxiv.org/pdf/2208.13321#page=4) reports finish precision of 84.7% for joint speech and text prediction versus 67.3% for audio alone at similar recall. [Less can be More, §4](https://arxiv.org/pdf/2609.11066#page=4) found a small F1 gain of 0.003 from adding prosody to audio on English telephone speech. Compare silence alone, audio and audio plus partial transcripts at equal false takeover rates. Include recognition delays.
- [JAL-Turn, Table 1](https://arxiv.org/pdf/2603.26515#page=9) classified complete Mandarin turns at 96.67% accuracy but short acknowledgments at 80%. Score complete, incomplete, acknowledgment and explicit wait separately. Retest each language and microphone.
- [Full-Duplex-Bench v1.5, Table 2](https://arxiv.org/pdf/2507.23159#page=3) reports that GPT-4o stopped in 0.23 s for interruptions and 0.21 s for brief acknowledgments. Fast stopping alone cannot show that the system understood the speaker. In hands-free replay, contrast “mm-hm” with “stop, wrong file.” Score continued playback, time to silence and correct handling of the replacement request separately.
- [FD-Bench, Table 5](https://arxiv.org/pdf/2507.19040#page=4) found more noise interruptions for two models as noise between simulated requests grew louder. [HumDial, §5.2](https://arxiv.org/pdf/2604.21406#page=3) found different leaders for interruption and rejection on acted conversations. Test keyboard clicks in gaps, constant fan noise, speaker echo and another person talking. Count false stops and missed cancels by condition.

## Memory and repeatability

[Supermemory's handbook](https://supermemory.ai/research/voice-agent-memory/) reports that a generic profile added no accuracy with strong retrieval. Its task-specific profiles missed detailed history. Compare no memory, a small opt-in preference profile and lookup on demand. Change a preferred player, restart, then delete the preference. Verify that the new value wins and deletion survives restart. Keep clipboard contents out of long-term memory. The vendor's call workloads give no desktop memory budget.

The [Vapi blog](https://vapi.ai/blog) describes [scenario simulations](https://vapi.ai/blog/vapi-simulations) with different caller behaviors and pass/fail logs. Use synthetic fixtures for repeatability and consented human recordings for timing checks. Simulated callers alone cannot establish real microphone performance.

## Rust verification plan

1. From `suja/`, run `cargo run -p suja --features local -- eval eval/toolcalls.ron` as a text baseline. Follow [live speech test setup](https://github.com/Crown-OS/suja/blob/2f4cc2fc62758870a8d7cdc32c5fd07e53857aeb/crates/suja-speech/tests/live_speech.rs) for audio. Feed identical PCM chunks into `suja-speech`. Record final words and number errors.
2. Use a scripted `ChatModel` and recording tool doubles in `suja-agent`. Inject cancellation before dispatch, during a delayed result and during playback. Assert no later calls, stale replies or queued audio from the canceled turn. Check already completed effects separately.
3. Repeat each feature in nested crownpositor with disposable files and isolated audio. Observe `suja watch`, use `suja talk toggle` and `suja cancel`, and check the crownbar orb returns to idle. Switch focus mid-request and verify no input reaches the wrong window.
4. In `sujad`, timestamp release, final transcript, first model output, tool completion and first audible sample with a monotonic clock and audio loopback. Measure cancel to last audible sample separately. Report counts, failures, median and p95 by device and cold or warm start. Track peak resident memory and CPU use alongside task success.
