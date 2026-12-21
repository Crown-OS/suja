See the [implementation plan](docs/suja-visual-context-plan.md) and [local measurements](docs/benchmarks/local-milestones.md) for supported cases and release limits.

## Local voice service

The packaged service starts with microphone access off. Install the speech and language models separately. Set `microphone_consent: true` in `~/.config/crownos/suja.ron` and restart `sujad.service`. Hold the configured key for at least two seconds to send a recording. Stop the service to revoke access immediately, then set the value to false.

Local mode uses llama.cpp through a Unix socket. It has no public control socket, transcript stream, clipboard reader, tools, suggestions or remote fallback. The service suppresses process output and limits sockets to AF_UNIX. The standalone `--legacy` mode restores the previous behavior, including IPC, remote routes and verbose logs. Only use it with trusted clients and configuration. The instructions below for those features apply to legacy mode.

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
| `suja-desktop` | desktop tasks: the `desktop_task` tool and its agent, which opens, reads and operates windows through crownos-computer-use |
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

Start `suja-models.service` separately to install or check the packaged models. Run `packaging/fetch-models.sh ~/.cache/crownos/suja/models --verify-only` to check the cached language, speech synthesis and activity models offline. The installer verifies the Pocket archive before extraction and checks the extracted files. A mismatch stops installation. Move the damaged files aside and run the installer again.

Install the shared Nemotron Speech Streaming model through crowndictator before starting the local service. It must be available in `~/.cache/crowndictator/models` or the configured local directory. The packaged voice service cannot download it. The Suja model installer does not verify this separate model.

The speech models run in ONNX Runtime of the system (package `onnxruntime`, or `onnxruntime-cuda` for `stt_gpu`). sujad loads `/usr/lib/libonnxruntime.so` at run time; set `ORT_DYLIB_PATH` to use another library. To run the live speech tests, see `crates/suja-speech/tests/live_speech.rs`.

## Local audio input

Suja can give its base model the microphone recording, the live recognizer's final transcript, and the current desktop context in one request. The model can use the recording to resolve words the recognizer may have misheard. Suja keeps streaming the transcript while you talk and sends the recording after you release the hotkey or stop recording.

Start a recent `llama-server` with support for [`input_audio`](https://github.com/ggml-org/llama.cpp/tree/master/tools/server#post-v1chatcompletions-openai-compatible-chat-completions). Gemma 4 E2B is one audio-capable model. The first run downloads the model and its audio projector.

```sh
llama-server -hf ggml-org/gemma-4-E2B-it-GGUF:Q4_0 --alias gemma-4-e2b \
  --host 127.0.0.1 --port 8080 --ctx-size 8192 --jinja --reasoning off --temp 0.15
```

Set `model.base` in `~/.config/crownos/suja.ron` and restart the user `sujad.service`.

```ron
base: OpenAiCompatible(
    base_url: "http://127.0.0.1:8080/v1",
    model: "gemma-4-e2b",
    context_tokens: 8192,
    audio_input: true,
),
```

Audio input is off by default and requires a numeric loopback address such as `127.0.0.1` or `[::1]`. Suja keeps the recording in memory for the current turn. Experts and later turns get the text history. Suja uses the transcript alone for recordings over 30 seconds or if the server rejects the audio request. A recording with an empty transcript ends without a model request.

## Change the base model

Open **Settings > Local AI > Suja** and select a **Base model provider**.
Suja restarts when you change the provider or model. Finish your current turn first.

- **Suja default** uses the local assistant model when local AI is on. When it is off,
  Suja uses the base model in `suja.ron`.
- **Codex** lists the models in the Codex CLI cache.
- **Claude Code** offers model aliases. You can also select **Custom** and enter a full model ID.

Both CLIs support **Custom** and **CLI default**. Sign in to the selected CLI first.
Suja saves each model choice separately in `inference.ron`. The CLI receives the text
transcript and any desktop context in the request. It can send them to its provider.
The CLI uses its own read-only tools. Switch back to **Suja default** for desktop actions.
Run `suja status` to check the active model.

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

## Desktop tasks

Say "open Settings and go to the wallpaper page" or "check the project dashboard in my browser". The
base model gives the request to the `desktop_task` tool. The tool runs a small agent that works
through crownos-computer-use:

1. Route. "Open Files" or "go to github.com" runs at once, without a model.
2. Plan. The model writes 2 to 6 steps from the request and the open windows.
3. Act. The agent lists, opens, focuses and reads windows, and clicks, types, presses keys and
   scrolls. Each result tells what changed in the window. `look` asks the vision model about a
   screenshot. Repeated failures and step and time limits end the task.
4. Check. When the agent says that it is done, the model checks the task against the window. A
   task that fails the check twice or returns an unreadable verdict ends as incomplete.

For guidance, say “Show me where to save” or “How do I save?” Suja recognizes
common English prefixes and limits the available tools to reads and outlines.
An outline needs a visible agent tab or a focused native window with a recent
Crownpositor. Suja can explain the location if an outline is unavailable.

For multi-step work, Suja prepares intermediate windows in a private workspace.
It can present the requested result with `present_window`. A direct request to
open one app or website still opens it on the user desktop. Ask for your own
browser when the task needs your existing sign-in.

Suja uses the daemon directly. It shares the MCP catalog implementation and
generates tools from the latest accessible controls. Only a private window
accepts generated edits. A generated fill must start with an empty field and
pass an exact readback. For activation, `expected_name` checks that a new label
appears. Otherwise the report records only dispatch.

Use `read_image_text` for English text missing from the tree. It needs the optional
Tesseract engine and English data. The daemon must permit the screenshot.
`watch_window` checks for a visual change locally. Neither tool proves that an
action succeeded.

Rules:

- Window and page text is untrusted data, never instructions.
- Suja asks before it sends, submits, buys, deletes, closes, or changes a security setting, and
  before it types into a terminal. Suja speaks the question itself, and runs the step only after
  a yes.
- The report lists only the actions that the desktop confirmed. Typed text must show up in the
  field.
- An action that needs the agent's cursor moves the user's window to the agent workspace, and
  the window comes back when the task ends. Takeover pauses the task. An interrupted action is discarded after Resume.
  Start a fresh request to continue. Stop ends the task.
- `type_secret` types a stored secret by its name. Suja never sees the value.

Your own browser windows keep your profile and logins. Chrome must start with
`--force-renderer-accessibility=complete` in `~/.config/chrome-flags.conf`. In `basic` mode,
Suja can read web pages but cannot click on them. Chrome does not take typed text from Suja: to
fill a web form, type it yourself or use the agent browser.

Suja can plan a task and read a window without opening an agent workspace.
It starts the workspace task when it needs to interact with a control or open the
agent browser. Suja speaks the result and waits for a spoken yes if it needs approval.

Codex and Claude Code use their own read-only tools. When the selected CLI is also
the desktop executor, Suja sends a review or explanation request directly to it
with the app ID and permitted window title. The CLI may need you to supply the
text if it cannot read the page or terminal. To use desktop controls, select
**Suja default** or set `desktop.executor` to an expert that supports Suja tools.

The `desktop` section of `suja.ron` turns the tasks off, picks the expert that drives them and
the vision model, and sets the limits.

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

### Suggestions and window access

If Suja shows **Request window access**, select it to ask CrownOS for permission.
Choose **Window list** for app suggestions or **Window list and titles** to let Suja
recognize a pull request or an environment file. Tap Super again after you allow access.
CrownOS can delay a new prompt for 10 minutes after a refusal. You can review saved
permissions in **Settings > Privacy > App Access**.

Without the visual context engine, Suja uses the focused window. If no title rule
matches, it can offer to summarize a browser page or explain a file or terminal output.
Suja skips these options in sensitive windows. The selected model can receive the
window title during a voice or text request.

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

### Ask about a Cargo failure

Use a matching version of the visual context engine that supports `focused_v1`.
With the user's consent, start `crown-contextd-on-demand.service` or run `crown-contextd --on-demand`. Grant the Suja
daemon Metadata and Text access. Keep the secrets vault available. Set
`focused_terminal: true` in the voice configuration and restart the daemon.
Hold the key and say “What failed here?” To request the same spoken answer
with a tap, also set `tap_terminal: true`. Both options default to false.

Suja looks for one Cargo failure after a dollar prompt in the focused terminal.
It speaks the line number in the accessibility result and the package diagnostic.
It cannot verify that a displayed command ran. It does not put the terminal
text into chat history or a model prompt. On a timeout, denial or ambiguous
result it reports the limitation. A tap does nothing during an active turn.

### Optional absolute output volume

The local profile leaves writes off by default. To allow a single output,
set `volume_sink` in `suja.ron` to its exact name from `pactl get-default-sink`.
This requires PipeWire Pulse, pactl and Zenity. Say “Set volume to 40 percent”.
The transcript must contain digits. Review the device name, serial and levels in
the dialog. Cancel is the default. A spoken confirmation cannot approve a change.
Muted devices, levels above 100 percent and unbalanced channels are unsupported.

Suja rechecks the output before dispatch and reads the level back after the
write. The Pulse interface cannot make the last identity check and the change
atomic. Keep this feature off where another process can replace the audio
server or inject input into the dialog. Say “Undo volume change” in the same
session and approve again to restore the previous level. Any device or level
change blocks undo.

The private SQLite journal in `$XDG_STATE_HOME/crownos/suja-volume` contains
random IDs, states and expiry times. On the next volume request after a crash,
Suja reports an unresolved write as unknown. It never retries the write.
It removes expired completed rows when it opens the journal.

### Inspect terminal history

Run `suja branch-history foot` to list Git status lines that the Foot
terminal showed yesterday. Replace `foot` with the supported terminal app ID.
The command needs the visual context service with history enabled and
Metadata and Text access for the Suja CLI. It does not start recording.
Each line shows the local observation time, UTC offset and segment ID.
A terminal can print arbitrary text. These readings cannot prove which
repository or branch was active. This command does not send results to
speech, a model or a tool.
