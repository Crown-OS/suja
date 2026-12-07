# Suja TODO

Plan for suggestions and agent tasks: docs/suggestions-plan.md

- [x] M0 Scaffold: workspace, lints, suja-proto, CLI skeleton
- [x] M1 Text agent loop: 28/32 on eval/toolcalls.ron (prompt tuned on these cases; checks tool name only; the model sometimes claims it ran a command it never called), first token about 70 to 200 ms, peak VRAM 3536 MiB (2026-11-13)
- [~] M2 Speech in: the Nemotron streaming recognizer of crowndictator (`streaming-asr`) + Silero on CPU through ONNX Runtime of the system, capture through crownui audio; the crowndictator reference clip gives WER 0 and a Pocket TTS sentence comes back (live tests in `suja-speech/tests/live_speech.rs`); accuracy gate on real voice not done
- [~] M3 Speech out: Pocket int8 on ONNX Runtime (port of the sherpa-onnx pipeline) with clause chunking, PipeWire playback; first audio of a sentence about 0.75 s on the laptop CPU; Kokoro and Kitten not ported; Pocket ONNX export is non-commercial
- [~] M4 Full pipeline: sujad runs; `suja status|say|ask|talk|watch`; typed turns, tool turns, follow-ups and the confirm-with-yes flow verified; hold-to-talk through the compositor hotkey (`crownos_keybind_v1`) wired but a real voice turn is untested
- [~] M5 Screen context: clipboard preview reaches the model (verified); primary selection via wl-paste wired; focused window through `crownos_context_v1` v2 (the plugin-host global allows one client, and crownplugind holds it); needs the text scope, which the compositor asks for on first use
- [~] M6 crownbar orb widget: `assistant` widget, orb icon, transcript panel; compiles and lints; bar not run with it; auto-open bubble and transcript row not done
- [~] M7 Packaging: PKGBUILD, sujad.service, suja-models.service, fetch-models.sh, suja.ron.example written; makepkg and a release build not run
- [~] M8 Model layer: `ChatModel` seam; local llama-server, OpenAI-compatible, Claude API, Claude Code and Codex backends; base-to-expert handoff; keys from crownos-secretsd. Unit and fake-server tests pass on CPU. Not done: the eval gate on the GPU, a live LM Studio base, a real Claude API and `claude -p` turn
- [ ] S0 to S6 Suggestions, overlay, agent tasks, redaction and the guard: see docs/suggestions-plan.md
  - [x] S0 Focus through crownos_context_v1, secret names in the VCE
  - [x] S2 `suja-suggest`, the overlay state in sujad, `suja suggest`, `eval/suggestions.ron`
  - [ ] S2 GPU time of the model order (the build host GPU was full)
  - [x] S1 suja side: sujad reads `context_pack` (80 ms limit, focus-only fallback) and sends picks to `remember`
  - [x] S1 nested test with the real engine: a focused `.env` gives pills that name its keys, and no value reaches sujad
  - [x] S1b crownos-computer-use redaction for Suja's agents (branch `redact-output`, b98d6f2)
  - [ ] S1b OCR for windows with no tree text, notifications, full nested test with a vault
  - [x] S3 `suja-overlay`, `suja tap`, nested test
  - [ ] S3 crownbar orb states, overlay excluded from capture (needs crownui)
  - [x] S4 interim: a chosen pill runs its task through `desktop_task` (nested test: the pull-request pill ran and Suja spoke the result)
  - [ ] S4 tasks, S5 secrets flows, S6 release
