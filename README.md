# Suja

Hold-to-talk voice assistant for CrownOS. By default everything runs on the laptop: a 4B language model on the GPU, speech recognition and synthesis on the CPU, tools for the shell, files, notes, media, volume, brightness, timers and the web, and a companion orb in crownbar.

## Layout

| Crate | Purpose |
|---|---|
| `suja-proto` | crownos-ipc contract shared with crownbar |
| `suja-model` | the model seam: transcript, tool calls, stream events and the `ChatModel` trait |
| `suja-model-llama` | the local model: sujad starts `llama-server` (package `llama-cpp`) on a UNIX socket and uses its Chat Completions API. The server keeps the prompt cache and finds the tool calls. `ggml-cuda` gives it the NVIDIA GPU |
| `suja-model-http` | credentials, server-sent events and errors for the remote backends |
| `suja-model-openai` | OpenAI-compatible backend: LM Studio, Ollama, llama-server, vLLM, OpenAI |
| `suja-model-anthropic` | Claude backend: Messages API, streamed tool use, prompt caching |
| `suja-model-cli` | agent CLIs as experts: Claude Code (`claude -p`) and Codex (`codex exec`), with their own read-only tools |
| `suja-router` | builds the base model, its fallback and the experts from the `model` section of `suja.ron` |
| `suja-agent` | the conversation, the tool-calling turn loop and the handoff to experts, for any `ChatModel` |
| `suja-tools` | the nine tools and their allow lists |
| `suja-speech` | Speech stages on ONNX Runtime of the system: Silero VAD, the streaming recognizer of crowndictator, Pocket TTS, sentence chunker |
| `suja-context` | focused window, clipboard and primary selection as text |
| `suja-suggest` | the pills that a tap of the hotkey shows: rules, predictions, preferences, ranking and the model order |
| `suja-overlay` | the backdrop and the pills that a tap of the hotkey shows (crownui layer surface) |
| `sujad` | the daemon: hotkey, capture, playback, orchestration, IPC |
| `suja` | command line: `talk`, `cancel`, `say`, `ask`, `status`, `watch`, `suggest`, `tap`, `choose`, `dismiss`, and with `--features local` also `chat`, `eval`, `eval-suggestions` |

## Models

```sh
packaging/fetch-models.sh ~/.cache/crownos/suja/models
```

The daemon looks in `/usr/share/crownos/suja/models` first, then `~/.cache/crownos/suja/models`.

In the package, `sujad.service` starts `suja-models.service`, which runs this script for `~/.cache/crownos/suja/models` until all the models are there.

Speech recognition uses the model of crowndictator (Nemotron Speech Streaming). sujad finds it in `~/.cache/crowndictator/models`, or downloads it from the Hugging Face hub at its first start, so the two apps keep one copy.

The speech models run in ONNX Runtime of the system (package `onnxruntime`, or `onnxruntime-cuda` for `stt_gpu`). sujad loads `/usr/lib/libonnxruntime.so` at run time; set `ORT_DYLIB_PATH` to use another library. To run the live speech tests, see `crates/suja-speech/tests/live_speech.rs`.

## Models and handoff

A fast **base** model talks to you. **Experts** are stronger models. When a request needs careful
reasoning, planning or long writing, the base calls the `handoff` tool and the expert answers you
directly, with the same tools. Say "ask claude ..." to go to an expert directly. See the `model`
section of `packaging/suja.ron.example`.

A backend needs a name and a credential, no code: `Llama(...)`, `OpenAiCompatible(...)`,
`Anthropic(...)`, `ClaudeCode(...)` or `Codex(...)`. The two CLI backends use your own `claude`
or `codex` login and their own read-only tools. A credential is `None`, `Environment(variable: "...")` or
`Secret(name: "...")` (crownos-secretsd). The config never holds a key.

With `Secret`, sujad asks crownos-secretsd for an HTTPS proxy session. The proxy adds the key to
requests for the bound host, so the key never enters sujad. Set it up once:

```sh
crownos-secrets add anthropic_api_key --kind api-key
crownos-secrets bind anthropic_api_key --agent exe:/usr/bin/sujad \
    --http-host api.anthropic.com --http-header x-api-key --http-format '{value}'
```

For OpenAI use `--http-host api.openai.com --http-header Authorization --http-format 'Bearer {value}'`.

## Build and run

```sh
cargo build --release
cargo run --release -p sujad            # needs ~3.6 GiB of free VRAM
suja watch                              # events in another terminal
suja ask "how much disk space is free"  # a turn from typed text
suja suggest                            # the pills a tap of the hotkey shows now
suja tap                                # open or close the overlay, as a tap of the hotkey does
suja choose 1                           # pick pill 1 of the open overlay
```

The hotkey is `Super` by default. sujad asks crownpositor for it through `crownos_keybind_v1`, and the user can change it in Settings > Keybinds > Applications.

- Tap it (release before 500 ms): sujad sends the `HotkeyTapped` event. A release from 500 ms to 1 s does nothing.
- Hold it: the microphone opens at 1 s. Release at 2 s or later to send what you said. An earlier release drops it.
- Press another key or a mouse button while you hold it: the recording is dropped, and the other chord works as usual.

`suja talk toggle` works without the hotkey.

## Checks

```sh
cargo fmt --check && cargo clippy --workspace -- -D warnings && cargo test --workspace
cargo run -p suja --features local -- eval eval/toolcalls.ron
cargo run -p suja --features local -- eval --models eval/models-with-expert.ron eval/handoff.ron
```

The local model needs `llama-server` on the `PATH`. A live test runs the backend on it:

```sh
SUJA_LIVE_MODEL=/path/to/model.gguf cargo test -p suja-model-llama --test live_server -- --ignored
```
