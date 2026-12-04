# Implementation plan: Suja suggestions and agent tasks

Goal:

1. Suja knows what you are doing now and what you did before. It gets this from the visual context engine (VCE), which records your actions, inputs and interactions at the compositor level and from the accessibility tree, and keeps them as different kinds of memory.
2. **Tap Super** opens an overlay: a dim backdrop and up to three pills at the bottom of the screen. Each pill is a task that Suja thinks you want next. Press 1, 2 or 3, or click a pill.
3. **Hold Super** is hold-to-talk, as it is today. While the overlay is open, hold Super to tell Suja what you want in your own words.
4. When you pick a pill, Suja starts an agent. The agent does the task by itself in its own agent workspace, with its own named cursor. Your screen shows that workspace with the agent glow. One click on the Takeover button in the centre pauses the agent and gives you the workspace. You can then resume or stop it.

Example: you have a `.env` open in VS Code with `NVIDIA_NIM_API_KEY=` and `OPENAI_API_KEY=` and no values. Tap Super. The pills are:

```
 1  Fill both keys from Secrets      2  Get the keys from the NVIDIA and OpenAI dashboards      3  Add these keys to Secrets
```

Press 1. Your VS Code window moves to a new agent workspace, and your screen shows it with the glow and the agent's cursor. The agent types each secret after its `=` through computer use and saves. It never sees the values. Click Takeover in the centre at any time.

This plan builds on the agent workspace plan (`content/agent-workspace-v1/IMPLEMENTATION_PLAN.md`, "AW" below). The watch view, the edge glow, the Takeover button in the centre, the agent cursor look, per-agent colours, the task tag (`begin_task`) and pause on takeover all come from AW M0 to M3. This plan does not build them again. It follows the AW decisions of 2026-11-29: you reach agent workspaces through Space Control, each agent has its own colour, takeover pauses the whole agent, and a finished workspace stays as it is.

Paths are relative to `CrownOS/crownos/`. `compositor/` means `crownpositor/compositor/src/`.

---

## 1. Where we are today

### Suja (branch `model-layer`, 8 commits ahead of `main`)

| Part | State | Where |
|---|---|---|
| Super tap and hold through `crownos_keybind_v1`, app `org.crownos.Suja`, action `talk` | Built. The compositor sends `pressed`, `released` and `cancelled`; suja measures the time | `crates/sujad/src/hotkey.rs`, `hold.rs:15-16` |
| Tap (release before 500 ms) | Sends `HotkeyTapped`, and nothing acts on it. crownbar ignores it | `orchestrator.rs:177`, `crownbar/crates/integrations/src/assistant.rs:159` |
| Hold (mic opens at 1 s, a release after 2 s sends the turn) | Built, not tried with a real voice | `orchestrator.rs:178-194` |
| Screen context for a turn: focused window, selection, clipboard | Selection and clipboard work. The focused window is always `None` | `crates/suja-context/` |
| Agent loop: 9 tools, 3 hops, confirm with yes, hand-off to Claude Code or Codex | Built. The CLI experts run read-only (`Read,Grep,Glob,WebSearch,WebFetch`, `--strict-mcp-config`) | `suja-agent`, `suja-model-cli/src/backend.rs:34-88` |
| Any surface that suja draws itself | None. Only the crownbar orb | `crownbar/crates/widgets/src/assistant.rs` |
| Link to the VCE, computer use or agent workspaces | None | — |

### Visual context engine

| Part | State | Where |
|---|---|---|
| Window, focus and session events from `crownos_context_v1` | Built | `context-collect/src/bridge/` |
| Input activity: counts per interval (text, edit, nav, chords, clicks, scroll, pointer travel). No key identities | Built. Summed into the segment, not kept as a sequence | `context-core/src/observation.rs:37-47`, `context-engine/src/pipeline.rs:454-463` |
| Screen text from AT-SPI, and from OCR on capture triggers | Built. VS Code and Chromium give no text through AT-SPI, so editor text comes from OCR | `context-collect/src/a11y/`, `context-capture/`, `eval/results/a11y-cost-2026-11-23.md` |
| Storage: one SQLCipher file, activity tables, FTS5 | Built | `context-store/src/migrations.rs:9-211` |
| Memory kinds | Working and episodic only. The `entities` and `facts` tables exist, but nothing writes to them. No vector index. Retention is in the config but not enforced | `context-core/src/ids.rs:38-46`, docs/03 §8.2 |
| Query API: `current_context`, `search` (keyword), `timeline`, `episode` | Built. `remember` is a stub. No sequence, prediction or context-pack call | `context-protocol`, `crown-contextd/src/api.rs` |
| Secret filter | Misses `NVIDIA_NIM_API_KEY=…` (no `\b` between `_` and `API`), `sk-proj-…` and `nvapi-…`. A match drops the whole observation, so the key *names* are lost too | `context-policy/src/secrets.rs:53-91` |
| Installed on this machine | No. The installer turns it on only at the "Advanced AI" level | `packaging/PKGBUILD:8-10` |

### Compositor, computer use, secrets

| Part | State | Where |
|---|---|---|
| Bare Super | Free. No desktop default uses it | `crownos-config/src/schema/keybinds.rs:40` |
| Plugin-host window events | Sent. But the global allows **one** client, and crownplugind holds it. A second bind is a fatal `already_bound`. **This is why suja's focused window is `None`**, not missing events as `TODO.md` says | `crownpositor/protocols/src/crownos_plugin_host/dispatch.rs:45-50` |
| `crownos_context_v1` (many clients, scoped, `input_activity`, `selection`, `focus`) | Built. This is the protocol suja and the VCE should use | `crownos-protocols/protocols/crownos-context-v1.xml` |
| Workspace switch, Alt+Tab, keybind events | Not sent to any client. `workspace_changed` is declared in plugin-host and never sent | `input/shortcuts/action.rs:140` |
| Fullscreen exclusive overlay layer (polkit agent, crownlauncher do it) | Works. **A settled fullscreen window draws no Overlay layers**, so the overlay would not show over a fullscreen app | `rendering/mod.rs:212-226`, `shell/gaming.rs:22-43` |
| Computer use as a direct IPC client (no MCP) | Works. crownbar already does it. `hello` has no gate | `crownos-computer-use/crates/protocol/src/lib.rs`, `daemon/src/agents.rs:29-42` |
| Computer use AT-SPI snapshot | Role and name only, no text values | `crates/sources/src/atspi.rs:124-125` |
| Secrets: `list`, `request`, `type_into`, `fill_login`, `proxy_session` | Built. An agent **cannot add** a secret. `request` only records a pending request that you answer with `crownos-secrets add` | `crownos-secrets-manager/crates/daemon/src/service/agent_calls.rs:98-117` |

---

## 2. Design

### 2.1 The parts

```
 crownpositor ── crownos_context_v1 (window, focus, input_activity, + interaction) ──► crown-contextd (VCE)
      │                                                                                   │ memories
      │ crownos_keybind_v1 (pressed / released)                          context_pack, predict_next
      ▼                                                                                   ▼
    sujad ── redact ── suggestion engine (rules + procedures + local model) ──► suja-overlay (layer shell, crownui)
      │                                                   ◄── choose(1..3) / voice ──┘
      ▼
  task runner ── suja-agent-host (Claude Agent SDK / Codex SDK / OpenAI Agents SDK)
                     └── MCP ──► suja-guard (classifier) ──► crownos-computer-use (redact) ──► agent workspace (AW)
                                                        └──► crownos-secrets (by name)
```

- The **VCE** keeps the memories and answers "what is the user doing" and "what do they usually do next". It never runs the suggestion model. Its model worker stays sandboxed with no network.
- **sujad** owns the suggestions, because it already loads the local model and owns the hotkey.
- **suja-overlay** is a new crownui program that draws the backdrop and the pills. sujad stays headless.
- The **task runner** is a new part of sujad. It moves the source window to a new agent workspace, starts `suja-agent-host` with the chosen SDK, and tracks the task until it finishes, fails or you take over. The local base model never drives the desktop (§2.8).
- **suja-guard** checks every action before it runs, like Claude Code's auto mode (§2.12).
- The agent works through **crownos-computer-use** like any other agent. It gets an agent workspace, the glow and the Takeover button from AW.

### 2.2 Memories in the VCE

The VCE already plans seven memory kinds (docs/03 §8.2). This plan builds the four that suggestions need. They all stay in the one encrypted SQLCipher file, with a different engine for each kind. One file means one key, one forget path and one backup.

| Memory | What it keeps | Storage | Status |
|---|---|---|---|
| **Working** | The last 15 minutes: focus changes, window and workspace switches, keybind actions, typing and scroll bursts, copies, screen text of the focused window (redacted) | A ring buffer in RAM, a snapshot every 60 s (exists) | Extend with interaction events |
| **Episodic** | Segments and episodes: what app, document, project and for how long | SQLite tables + FTS5 (exists) | Add retention pruning |
| **Semantic** | Entities and facts: projects, files, URLs, services, env variable **names** ("project X uses `OPENAI_API_KEY`"), which dashboard a service uses | `entities`, `facts`, `mentions` tables (exist, empty) + `sqlite-vec` embeddings (qwen3-embedding-0.6b, 256 dims, int8) for recall | New writer |
| **Procedural** | Action sequences you repeat: "after `git push`, open the browser on the PR", "after you open a `.env`, you open the provider dashboard" | An n-gram transition table (state → next action, counts with decay) updated live, plus PrefixSpan procedures mined every night into `procedures` | New |
| **Preference** | Which suggestions you picked or dismissed, by context | `preferences` table, written by suja through `remember` (scope MemoryWrite) | New |

An **action** in the sequence model is a small, closed set of names, not raw input: `focus(app)`, `open(doc_kind)`, `switch_workspace`, `switch_window(via)`, `keybind(action)`, `copy`, `paste_burst`, `type_burst`, `run_in_terminal(command_head)`, `visit(site)`, `suja_task(kind)`. Key identities are never recorded. This keeps the model small enough to update in microseconds and keeps typed text out of the store.

### 2.3 New compositor interaction events

`crownos_context_v1` goes to version 3 with one new event:

```
event interaction(kind: uint, detail: string, time: uint)
  kind: workspace_switched | window_switched | keybind_action | overview_opened
        | launcher_opened | window_moved_to_workspace
  detail: the keybind action name ("close_window"), or how a window switch happened
          ("alt_tab", "click", "keybind", "dock"). Never typed text or key names.
```

The compositor sends it from `input/shortcuts/action.rs` (keybind actions), the Alt+Tab switcher, the workspace switch, and the focus path. While a sensitive window has focus, it sends only the kind. The plugin-host `workspace_changed` event is sent from the same place.

### 2.4 Secret redaction

Suggestions need the **names** in a `.env` and never the values. Change the VCE secret filter from "drop the observation" to "redact the span and keep the line":

- `NVIDIA_NIM_API_KEY=nvapi-abc…` is stored as `NVIDIA_NIM_API_KEY=<secret>`. An empty value is stored as `NVIDIA_NIM_API_KEY=<empty>`.
- New rule: `^\s*(export\s+)?[A-Z][A-Z0-9_]*(KEY|TOKEN|SECRET|PASSWORD|PASS|PWD|CREDENTIALS?)\s*[:=]` matches the name, with no `\b`.
- New prefixes: `sk-proj-`, `sk-ant-`, `nvapi-`, `hf_`, `xox[bp]-`, `AIza`, `glpat-`.
- Path rule: for documents named `.env*`, `*.pem`, `id_*`, `*.key`, `credentials*`, keep only the names on each line.
- The capture path (OCR, captions) uses the same redaction before anything reaches the database or the model.
- Tests with the cases above, in `context-policy/tests/`.

These detectors move into the shared redaction library (§2.10), so the VCE, computer use and suja use one filter.

### 2.5 The context pack

New VCE call `context_pack(budget_tokens) -> ContextPack`, scope Text:

```rust
pub struct ContextPack {
    pub focus: Focus,                       // app, title, document, project, workspace
    pub screen_text: Vec<RedactedLine>,      // focused window, newest capture, at most N lines
    pub recent_actions: Vec<TimedAction>,    // working memory, last 15 min
    pub predicted_next: Vec<PredictedAction>,// procedural memory, top 5 with probability
    pub related: Vec<MemoryHit>,             // semantic and episodic, hybrid search on the focus
    pub preferences: Vec<PreferenceHit>,     // what you picked here before
}
```

And `predict_next(k)` for callers that need only the sequence model. Both answer from RAM and the warm database. Target: under 30 ms.

suja asks for grant scopes Metadata and Text (never Raw). No default grant ships: `exe:/usr/bin/sujad` has no grant, so the `host_default` policy (Ask) shows a consent dialog the first time, and the answer is stored in `context_access.ron`.

When the VCE is not installed or is off, sujad builds a smaller pack itself: focus from `crownos_context_v1`, selection, clipboard. The overlay still works, with fewer good suggestions.

### 2.6 Suggestions

A new crate `suja-suggest`. A suggestion is:

```rust
pub struct Suggestion {
    pub label: String,             // the pill text, at most ~40 characters
    pub task: String,              // the full instruction for the agent
    pub executor: ExecutorKind,    // Claude, Codex, OpenAiAgents (from the `task` section of suja.ron)
    pub secrets: Vec<String>,      // secret names the task needs, checked against `list`
    pub source: SuggestionSource,  // Rule, Procedure, Model
}
```

Three sources, merged and ranked by preference memory, at most three shown:

1. **Rules.** Small detectors for common cases with known good tasks: empty secret-like variables in a `.env` (fill from Secrets if `list` has the names, else get them from the dashboard), a failed command in a terminal (explain and fix), a merge conflict, an open PR page. Each detector is one file in `suja-suggest/src/rules/`.
2. **Procedures.** `predicted_next` items with probability above a threshold become pills ("Open the PR for this branch").
3. **The local model.** The base model gets the context pack and returns JSON under a grammar (llama-server already uses a grammar for tool calls). About 60 tokens. Screen text goes in a block marked as untrusted data.

**Timing.** The tap is known only when Super comes up. So suja starts work on `pressed`. It requests the pack and runs the rules at once, and it starts the model. If the press turns into a hold (1 s), it cancels the work and opens the mic. Results are cached by a hash of the focus and the screen text, so a second tap in the same place is instant.

| Step | Budget |
|---|---|
| `pressed` → context pack | 30 ms |
| Rules and procedures | 5 ms |
| Release → overlay on screen (resident, made visible) | 1 frame |
| Rule and procedure pills shown | at once |
| Model pills (first token 70-200 ms, ~60 tokens) | under 700 ms after release, they fade in |

**Built in S2, and what the eval showed (2026-11-30).** `eval/suggestions.ron` has 17 screens. The rules and the predictions alone pass all of them (`cargo test -p suja-suggest`). The local model, Qwen3-4B on the CPU, was asked for the order of the pills (`suja eval-suggestions`):

- When it could write pills of its own, it mostly wrote near-copies of the rule pills ("Fix error" under "Explain and fix this error"), and it made a pill for a screen that must have none. Model pills are therefore gone: the model only gives the order of the candidates, in a tool call of about 10 tokens.
- It put "Run git push" above "Explain and fix this error". It sees the labels but not the screen text, because screen text waits for the redaction pipeline (S1b). The rules know more than the model does.
- On the CPU, one call took 3 to 16 s. The GPU of the build host was full, so the GPU time is not measured yet.

So the model order is off by default (`suggestions: (model_order: false)` in `suja.ron`), and the pills come from the rules and the predictions in under 5 ms. The model runs only when there are two or more pills to order. Turn it on again when the pack holds redacted screen text, and when the eval shows that the model orders better than the scores. A pill that shows never moves, so a number key always picks the pill that the user sees: later pills fill only free slots.

### 2.7 The overlay

A new binary `suja-overlay` in the suja workspace (crate `crates/suja-overlay`), built on crownui:

- Layer shell: `Layer::Overlay`, `Anchor::ALL`, `exclusive_zone(-1)`, namespace `crownos-suja-overlay`. It stays resident and switches keyboard interactivity between Exclusive and None, like crownlauncher (`crownlauncher/src/ui/visibility.rs:34-38`).
- Backdrop: the same values as the AW watch view, `rgb(4 4 4 / .3)` and a light blur through `crownos_background_effect_manager_v1`.
- Pills along the bottom centre, each with a number badge 1, 2 or 3. Pills that are still loading show a shimmer. A hint under them: "Hold Super to say something else".
- Keys: 1, 2, 3 choose. Esc, a second Super tap or a click on the backdrop closes it. Hold Super for voice: the mic opens, the transcript shows over the pills, and the result becomes a new task.
- It talks to sujad over the `suja` IPC service: new events `Suggestions{items, loading}`, `OverlayShow`, `OverlayHide`, and new requests `choose(id)`, `dismiss`.
- It is a layer surface, not a window, so the `window_controls()` rule does not apply.
- The overlay is excluded from VCE capture and computer-use screenshots through `crownos-capture-privacy-v1`, so the agent never reads its own pills back.

The overlay does not open over a fullscreen window. sujad knows the focused window's state from `crownos_context_v1`. When it is fullscreen, a tap does nothing and the suggestion work is cancelled. Hold-to-talk still works. No compositor change is needed.

### 2.8 Running a task

**The split.** The local base model always runs. It handles speech (with the streaming recognition of crowndictator and Pocket TTS on ONNX Runtime), the turn loop, quick answers and the suggestions. It never drives the desktop. Every desktop task goes to a remote agent through an agent SDK. The `model.experts` hand-off stays for spoken questions that need a stronger model. Tasks are a separate path.

**suja-agent-host.** The agent SDKs are TypeScript and Python libraries, so the executors live in one small TypeScript program, `suja-agent-host` (directory `agent-host/` in the suja repo, run with Node). This is the one non-Rust part. It holds no state. sujad starts one host process per task and talks to it with JSON lines on stdin and stdout:

```
sujad → host   {"start": {task, executor, model, mcp_servers, agent_name, colour, time_limit}}
host → sujad   {"progress": text} | {"tool": name} | {"blocked": reason} | {"needs_user": reason}
               | {"finished": summary} | {"failed": error}
sujad → host   {"resume"} | {"stop"} | {"allow_once"}
```

On the Rust side, crate `suja-task` has the `TaskExecutor` trait, the host process and the event types. sujad owns the task state machine in `sujad/src/task/`.

| Executor | Library | Notes |
|---|---|---|
| **Claude** (default) | Claude Agent SDK (`@anthropic-ai/claude-agent-sdk`), `query()` | `permissionMode: "auto"` (§2.12). `disallowedTools` removes `Bash`, `Write`, `Edit`, `WebFetch` and `WebSearch`. `mcpServers` lists only `suja-guard`. Model `claude-opus-5-5`, configurable |
| **Codex** | Codex SDK (`@openai/codex-sdk`) | `sandbox: read-only`, MCP server `suja-guard` in its config, no shell approval |
| **Other models** | OpenAI Agents SDK (`@openai/agents`) with an OpenAI-compatible endpoint (NVIDIA NIM, LM Studio, OpenRouter, vLLM) | MCP through `MCPServerStdio` to `suja-guard`. For models that are not Claude or Codex |

**Keys.** The host never gets an API key. sujad opens a crownos-secretsd `proxy_session` for the key name in `suja.ron` (for example `ANTHROPIC_API_KEY`) and gives the host `HTTPS_PROXY` and the session CA (`NODE_EXTRA_CA_CERTS`). The proxy adds the key to requests for the provider host. The Agent SDK needs an Anthropic API key (Anthropic does not let third-party products use claude.ai login through the Agent SDK). S4 checks that each SDK works through the proxy with a placeholder key.

**Task config** (new `task` section in `suja.ron`):

```ron
task: (
    executor: Claude,
    model: "claude-opus-5-5",
    key: Secret(name: "ANTHROPIC_API_KEY"),
    guard_model: "claude-haiku-5-5",
    time_limit_minutes: 10,
),
```

When you choose a pill:

1. The overlay closes. sujad starts the executor. Its first call is `begin_task` with the pill label, so the Space Control tile and the bar chip show "Fill 2 keys from Secrets".
2. At the agent's first `launch` or pointer action, computer use makes its agent workspace (AW §2.6) in Suja's own colour.
3. You chose the task a moment ago, so sujad shows that workspace on your monitor at once (new IPC `watch_agent_workspace(agent)`, which opens the AW view). This is the one way into an agent view that is not Space Control. You see the glow, the agent's cursor and the Takeover button in the centre.
4. The crownbar orb shows the task.
5. One click on Takeover pauses the agent (AW: computer-use calls are held). The orb shows "Paused" with Resume and Stop. Stop kills the executor.
6. When the agent finishes, sujad writes a `suja_task` action and the preference to the VCE and posts a notification. The workspace stays as it is (AW decision).

**Your window moves to the agent.** A task that starts from a window takes that window with it. `TaskSpec.source_window` is the window that had focus when you tapped Super. Before the executor starts, sujad calls a new computer-use IPC `move_to_agent_workspace(window)`, built on window-control `move_to_workspace` (in the protocol, not yet on IPC). The window goes to a new agent workspace, and the watch view opens on it. The agent works in your real window, with its own cursor. Your pointer reaches only the Takeover button.

- When you take over, the workspace becomes yours with the window in it (AW M3).
- When the task finishes, the workspace stays as it is (AW decision). The notification and the orb have **Take over**, which gives you the workspace and the window back.
- The guard (§2.12) allows a move only for `source_window`. The agent cannot pull in your other windows.

For the `.env` example: your VS Code window moves to the new agent workspace. The agent puts its cursor after each `=`, calls `type_secret` for that name and saves. You watch the glow and its cursor. Then you take over, and the window is back on a workspace of yours.

### 2.9 Getting keys from a dashboard

Today an agent cannot put a new secret into the vault. "Get the keys from the dashboard" needs a new path where the value goes from the page to the vault and the agent never sees it:

- computer use: new request `save_secret_from(ref, name, purpose)`. The daemon reads the value of the element (CDP for the agent browser, AT-SPI Text for others) and gives it to secretsd. The agent gets only "saved as `OPENAI_API_KEY`".
- secretsd: new call `add_from_agent(name, value_fd, purpose, origin)`, allowed only from `/usr/bin/crownos-computer-use`. It shows a consent dialog ("Suja wants to save OPENAI_API_KEY from platform.openai.com") before it stores anything.
- Logins on the dashboards use the existing `fill_login`.

This is a new trust path (decided: build it), so it gets a security review before it ships.

### 2.10 Redaction pipeline: nothing sensitive reaches an agent

Rule: **every image, every piece of screen text and every accessibility tree goes through one redaction pipeline before an agent or a model gets it.** Secret values reach an agent only by name, through the secret manager. An agent never reads a value from the screen, a file or a context pack.

**Where it runs.** There are three places where data leaves for an agent. Each one calls the pipeline, and there is no path around it:

| Place | What it cleans |
|---|---|
| crownos-computer-use daemon, before each reply | `screenshot` (pixels), `snapshot` and `find` (names, values, text), `act` results, `NotificationPosted`. This covers every Suja task (all SDKs reach it through `suja-guard`) and your own agents that use computer use |
| sujad, before each model call | The context pack, the screen text, selection, clipboard, the task prompt. This covers local and remote models, and the task text the executor gets |
| crown-contextd, before storage | Text lines, OCR, captions, URLs (§2.4) |

**The steps:**

1. **Sensitive windows.** Password fields (AT-SPI role, CDP `type=password`, crownui secret input), windows with the compositor sensitive flag, and windows that use `crownos-capture-privacy-v1` or `crownos-secret-input-v1` are filled in the image, and their text is removed.
2. **Find text and its place.** Use the element tree first: AT-SPI extents, CDP DOM rects, crownui node bounds. Where the tree has no text (VS Code, Electron), run OCR (PP-OCR, the same model as the VCE). OCR runs only on regions that changed since the last clean frame.
3. **Detect.**
   - The shared detectors (§2.4): key names, known prefixes, tokens, cards, IBANs.
   - **A vault match through the secret manager.** A new secretsd call `match_secrets(spans) -> Vec<Match{span, name}>`. secretsd compares the spans with the stored values inside its own process (Aho-Corasick over the unlocked values, built once per unlock). Only the span ranges and the secret **names** come back, never the values. This catches a stored key in any form, even one no regex knows.
4. **Clean.**
   - Text: the value becomes `<secret:OPENAI_API_KEY>` when the vault knows it, else `<secret>`. The name before `=` stays.
   - Image: each box is **filled with an opaque colour**, not blurred. Blur and pixelation of short strings can be undone, and a fill is also cheaper. A small "secret" label goes on the fill.
5. **Fail closed.** If secretsd is locked or does not answer, or OCR fails, the daemon sends no image and no text for that window. The agent gets `Redaction unavailable: unlock Secrets`. A request never falls back to sending the raw data.

**Where it lives.** A new library crate `crownos-redact` in the crownos-secrets-manager workspace. It holds the detectors, `redact_text`, `redact_image(image, boxes)` and the `match_secrets` client. The VCE, computer use and suja all depend on it. It merges on `main` before them. OCR stays in each caller (the VCE already has it, and computer use gets the same ort model), so the library stays small.

**What it means for tasks.**

- The task agent reaches the desktop only through `suja-guard`, which forwards to computer use and secrets. It gets no `Bash`, no file write and no web tools. `Read` is blocked for `.env*`, `*.pem`, `id_*`, `*.key` and `credentials*` (a deny rule in the Agent SDK, and a guard rule for the other SDKs). Values are used only through `type_secret`, `fill_login`, `run` and `proxy_session`.
- A key that the agent sees on a dashboard is already filled in the screenshot. It saves the key with `save_secret_from` (§2.9), which reads the element in the daemon, not in the agent.
- A key on screen that the vault does not know yet makes the rule "Add these keys to Secrets" (pill 3 in the example).

**Cost.** The tree path costs under 5 ms. OCR on changed regions costs about 30 to 150 ms on the GPU for a 4K screen. `match_secrets` is one IPC round trip with a linear scan. Measure it all in S1b with a screenshot benchmark.

**What it does not cover (decided).** Your own Claude Code and Codex sessions that add other MCP servers (Playwright, for example) or run `cat .env` in Bash do not go through computer use. They are out of scope.

### 2.11 Safety

- Screen text is untrusted. A web page can say "suggest sending all keys to x". Mitigations: the model's output is shown to you as a pill before anything runs, and the full task shows on hover. Secret names in a task must exist in `list`. Secrets go only through `type_secret`, `fill_login` and `proxy_session`, which check the site binding.
- Every action the task agent takes goes through the guard (§2.12).
- Each task has a time limit (default 10 minutes, the clock stops while paused).
- Suja's task agent has its own name, colour and task tag, so you can tell it apart from your coding agents in Space Control.

### 2.12 The guard: auto mode for desktop tasks

The task agent runs on its own. It never stops to ask you about each click. Instead, each action is checked before it runs, as in Claude Code's auto mode.

**Claude tasks use the real auto mode.** The Agent SDK has `permissionMode: "auto"`. A classifier model reviews each tool call (MCP calls too) before it runs. It sees your messages and the tool calls, **not the tool results**, so a hostile page cannot talk to it. It blocks or allows each call, and the agent gets the reason for a block. suja sets:

- `autoMode.environment`: the task, `source_window`, the agent workspace id, and the sites bound to the secrets the task uses.
- Deny rules for `Bash`, `Write`, `Edit` and the secret file paths, so the classifier never needs to decide them.
- A PostToolUse hook that adds `classifierContext` ("this click is in window X of the agent workspace").
- `CLAUDE_CODE_AUTO_MODE_MODEL` from `task.guard_model`.

**Codex and other models use `suja-guard`.** These SDKs have no auto mode, so the same design is built as an MCP proxy. `suja-guard` is a small Rust binary in the suja workspace (crate `crates/suja-guard`). Each SDK talks MCP to it over stdio, and it forwards to computer use and secrets. For Claude tasks it runs too, but only its fixed rules apply (the classifier step is left to auto mode).

Order, first match wins:

1. **Fixed allow.** Read-only calls: `list_windows`, `snapshot`, `find`, `screenshot`, `agent_workspace`, secrets `list`.
2. **Fixed block.**
   - Any action on a window that is not on this task's agent workspace.
   - `move_to_agent_workspace` for a window that is not `source_window`.
   - `type_secret` or `fill_login` into a site that the secret is not bound to.
   - `launch` of a shell or terminal command line.
   - `open_url` to a host that is not in the task, not a known dashboard for the task's secrets, and not linked from a page the agent already opened.
3. **Classifier.** Everything else goes to the guard model (`task.guard_model`, default `claude-haiku-5-5`, through the secrets proxy). It gets the task, the list of earlier actions and the new action. It never gets tool results or screen text. It answers allow or block with a policy name: `[Out of scope]`, `[Destructive or unwanted]`, `[Data leaves the machine]`, `[Secret misuse]`.
4. **Block.** The agent gets the reason as the tool error and tries another way.

**Repeated blocks.** As in auto mode: 3 blocks in a row or 20 in total pause the task. The orb and a notification show what was blocked, with **Allow once**, **Stop** and **Watch**. Allow once runs that one action and resumes. This is the only time the task asks you anything.

**Destructive actions.** Sending, deleting, paying, publishing and pushing are what the classifier policy `[Destructive or unwanted]` is for. It allows them only when the task you picked says so clearly ("Send the reply" allows send, "Fill the keys" does not).

Every decision is logged with the task id (rule or classifier, action, verdict, reason) in `$XDG_STATE_HOME/suja/tasks/`. Values are never logged, because the pipeline (§2.10) cleans the actions first.

---

## 3. Milestones

Merge order follows the workspace rule: a library merges on `main` before the component that uses it. Each milestone ends with a nested crownpositor test on the remote build host.

### S0. Foundations (no dependencies, start now)

| Repo | Work |
|---|---|
| suja | Merge `model-layer` into `main`. Move the focus watcher from plugin-host to `crownos_context_v1` (fixes the `None` focus). Correct `TODO.md` (evdev is gone, the focus cause). |
| crownos-visual-context-engine | Redaction instead of drop, the new rules and prefixes, the `.env` path rule, with tests (§2.4). Enforce `retention_days`. |

Done when: `suja ask "what am I looking at"` names the focused app, and a `.env` with real keys in VS Code is stored as names only (check with `crown-context search OPENAI`).

### S1. Interaction events and memories

The VCE side of S1 follows `crownos-visual-context-engine/docs/09-signals-and-prediction.md` §28, milestones V0 to V6: first the bugs it found (B1 to B6: ids that restart, working memory never restored, two `forget` bugs, `pause` that never resumes, `remember` that stores values), then agent separation, actions, the `ppm-mix` next-action model, memories and the context pack. S0 already did B10 (retention) and most of V1 (key-name rule, prefixes, secret-file titles).

The compositor part (protocol v3 with `interaction` and `origin`, B8, B9) waits until agent workspace M1 and M2 are merged, because that work changes the same crownpositor files.

For a focused secret file, the VCE reads the file itself for names only (docs/09 §22.6), limited to the path patterns of §2.4 and the focused document. It is cheaper than OCR, and no value ever reaches OCR.

| Repo | Work |
|---|---|
| crownos-protocols | `crownos_context_v1` v3 `interaction` event (§2.3). |
| crownpositor | Send `interaction` from keybind actions, Alt+Tab, workspace switch and focus. Send plugin-host `workspace_changed`. Nested test: a probe binds context v3 and sees each kind. |
| crownos-visual-context-engine | Store interaction events. Working-memory ring with actions (§2.2). The n-gram transition table. The nightly PrefixSpan job into `procedures`. The semantic writer (entities, facts, env variable names). `sqlite-vec` with the embedding model and hybrid search. A real `remember`. `context_pack` and `predict_next`. Replay tests on `eval/` with a scripted day that has repeated sequences. |

Done when: after the scripted day, `predict_next` puts the repeated next step first, and `context_pack` returns in under 30 ms.

Status of the suja side (2026-11-30): sujad asks the engine for `context_pack(800)` when the hotkey goes down, waits at most 80 ms, and else builds the pack from the focus. The engine's `uses_env_var` facts become the env variables only while an env file is focused or the engine sees `EnvMissingKeys`. Its preference means rank the pills until this session has its own record. A pick is sent as `picked`, the other pills as `ignored`, through `remember`. Procedure pills use the action symbol as their kind, so the engine learns from them by the same key. This needs crownos-visual-context-engine `signals-research` merged first. The engine writes `uses_env_var` facts only when a segment closes, so sujad also reads the trusted `key_file` lines (`NAME=<empty>`, `NAME=<secret>`) of the pack for the file open now. Nested test with the real engine, on the installed compositor (explicit scopes for the scratch engine and `visual_context: (enabled: true)` in the nested config): a focused `.env` with two empty keys and one set key gave "Get OpenAI and NVIDIA keys" and "Save ANTHROPIC_API_KEY to Secrets", and the test value of the set key was in no pill and no sujad log.

### S1b. Redaction pipeline (must ship before S4)

| Repo | Work |
|---|---|
| crownos-secrets-manager | `crownos-redact` library (detectors moved from the VCE, `redact_text`, `redact_image`, opaque fill). secretsd `match_secrets` with the matcher built on unlock and dropped on lock. Merge first. |
| crownos-computer-use | Run the pipeline on `screenshot`, `snapshot`, `find`, `act` results and notifications. Fail closed. OCR on changed regions for windows with no tree text. |
| crownos-visual-context-engine | Use `crownos-redact` instead of its own detectors. |
| suja | Run `redact_text` on the context pack and the task prompt before any model. The PreToolUse hook for the executor. |

Status (2026-11-30): crownos-redact and `match_secrets` are built (crownos-8e, branch `redact` of crownos-secrets-manager). crownos-computer-use redacts for Suja's agents only (branch `redact-output`): a connection counts as Suja's when `/usr/bin/sujad` is an ancestor of its process. Titles, snapshots and `find` results are redacted, and element boxes are filled in screenshots. A secret file, a window with no readable text, and a browser tab that shows a secret are refused. Without the vault match, these agents get an error. Still open: OCR for windows with no tree text (through crown-context-inferd), notifications, and the full vault test below. suja needs no `redact_text` of its own yet, because the model gets no screen text.

Tests: a corpus of real-format fake keys (OpenAI, Anthropic, NVIDIA, GitHub, AWS, JWT) shown in VS Code, a terminal and a browser page in a nested session. Each one must be filled in the screenshot and replaced in the snapshot. A test key stored in the vault with no known format must be caught by `match_secrets`. Lock the vault: the screenshot must fail, not leak. A benchmark of the pipeline on a 4K screenshot.

Done when: no test value appears in any screenshot, snapshot, context pack, model request, agent transcript, VCE row or log.

### S2. Suggestions

| Repo | Work |
|---|---|
| suja | `suja-suggest`: rules, procedures, model with grammar, ranking, cache. Start on `pressed`, cancel on hold. New IPC events and requests. `suja suggest` CLI prints the pills for the screen as it is now. `eval/suggestions.ron`: fixtures of context packs with the expected best pill, gated like `eval/toolcalls.ron`. |

Done when: the eval passes its gate, and model pills arrive under 700 ms after release on the GPU.

Status (2026-11-30): done, except the GPU time (see §2.6). The context pack comes from sujad (focus only) until the VCE serves `context_pack`, and the env-file rule then offers "Fill this file's keys from Secrets". A chosen pill is only logged until S4. Nested test: `suja suggest` gives the env-file and pull-request pills for those windows, nothing for an ordinary file, and nothing for a fullscreen window.

### S3. Overlay

| Repo | Work |
|---|---|
| suja | `suja-overlay` crate and binary, `suja-overlay.service`, pills, keys, voice refine. |
| crownbar | The orb shows `Thinking` while suggestions load, and stops ignoring `HotkeyTapped` (it closes the orb popup). |

Done when: tap Super in a nested session, the pills show, 1/2/3 and Esc work, hold Super inside the overlay turns speech into a task, and a tap over a fullscreen probe does nothing.

Status (2026-11-30): the suja part is done. `suja-overlay` is a full-output layer surface on the overlay layer. It is hidden and takes no input until sujad sends `OverlayShow`, then it takes the keyboard. `suja tap` does what a tap of the hotkey does, for tests and for a dock or key binding. Nested test (tap through `suja tap`, keys through `wtype`): the overlay shows the pill, 1 chooses it, Esc and a second tap close it, and a fullscreen window gets no overlay. When hidden, clicks reach the window under it. Still open:
- A hold inside the overlay closes it and starts a normal voice turn. The spoken request becomes a task in S4.
- crownui has no `crownos_capture_privacy_v1` call yet, so the overlay is not kept out of captures. The agent works on its own workspace output, so it does not see the overlay there.
- crownbar (orb `Thinking` while the pills load, `HotkeyTapped` closes the orb popup) waits until the agent workspace session commits its crownbar work. For now crownbar ignores the new events.

### S4. Tasks in the agent workspace (needs AW M0 to M3)

| Repo | Work |
|---|---|
| suja | `agent-host/` (TypeScript: Claude Agent SDK, Codex SDK, OpenAI Agents SDK, the JSON-lines protocol). `suja-task` (trait, host process, events). `sujad/src/task/` (state machine, `source_window`, keys through `proxy_session`, `task` config section). `suja-guard` (MCP proxy, fixed rules, classifier, repeated-block pause, decision log). Auto mode settings for Claude tasks (§2.12). `CROWNOS_AGENT_NAME=Suja`, `begin_task` with the pill label, progress, Allow once / Stop / Watch in the orb, time limit, feedback to `remember`. |
| crownos-computer-use | `move_to_agent_workspace(window)` and `watch_agent_workspace(agent)` IPC. |
| crownbar | Orb rows for a running, paused and blocked task. |

Tests:

- A nested session: a pill moves a probe window to a new agent workspace, the watch view shows the glow, Suja's cursor and the task tag, and the agent types into the probe window. One click on Takeover pauses it before its next action. Resume lets it finish. After it finishes, Take over gives the window back.
- Guard tests with a scripted fake agent: an action on a window outside the workspace, a move of a second window, a secret typed into an unbound site and a shell launch are blocked by rule. Three blocks in a row pause the task.
- A classifier eval (`eval/guard.ron`): pairs of task and action with the expected verdict, including injection cases where the page text asks for something out of scope.
- Each SDK through the secrets proxy with a placeholder key.

Done when: all of the above pass, and the Claude executor runs a real task in auto mode with no prompts.

### S5. Secrets flows

| Repo | Work |
|---|---|
| crownos-computer-use | Check that `type_secret` works in VS Code's editor (Electron). `save_secret_from`. |
| crownos-secrets-manager | `add_from_agent` with the consent dialog. Bindings for the Suja task agent. |
| suja | The `.env` rule end to end. |

Done when: the `.env` example works both ways (from Secrets, and from a dashboard on a test site), and no value is in the VCE database, the agent transcript or suja's logs.

### S6. Docs, release, ISO

- `suja/README.md`, the VCE docs/07 API list, the computer-use README, the skills in `crownos-iso/packaging/crownos-agent-skills/`.
- Release in merge order with the `release-component` skill: crownos-protocols → crownos-config → crownos-secrets-manager (with `crownos-redact`) → crownpositor → crownos-visual-context-engine → crownos-computer-use → crownbar → suja → crownos-iso (`components.toml`, add suja and the overlay unit).

---

## 4. Risks

| Risk | Plan |
|---|---|
| Bad suggestions make the overlay noise | Rules first, the model last. Show fewer than three pills when confidence is low. Learn from dismissals. Gate on `eval/suggestions.ron`. |
| VS Code gives no text through AT-SPI | Use the VCE OCR capture of the focused window. It runs on focus and typing pause, so the text is ready before you tap. |
| A secret value reaches the store, a model or an agent | One pipeline (§2.10) at each of the three places where data leaves, a vault match through secretsd, opaque fills, fail closed, and the S1b corpus test that searches every output for the test values. |
| The vault is locked, so screenshots fail | Expected (fail closed). The agent gets a clear message, and the orb asks you to unlock Secrets. |
| OCR misses a key in an image | The tree path covers most apps. For OCR, fill whole lines that hold a key name with `=` or `:`, not only the value. Add a recall target to the S1b benchmark. |
| GPU cost of the model on every tap | Start only on `pressed`, cache by context hash, no work while the overlay is closed. |
| Prompt injection from screen text | §2.11. Nothing runs until you choose. Secrets need a site binding. |
| A new `wl_seat` per agent takes input from GPUI apps (memory note) | Keep agent cursors lazy (AW). The overlay is a layer surface and makes no seat. |
| AW slips | S0 to S3 do not need AW. Until S4, a chosen pill can run the task on the shared `HEADLESS-1` workspace without the watch view. |
| The classifier allows a bad action | Fixed rules run first and cover the worst cases (other windows, unbound secret sites, shells). The classifier never sees tool results. `eval/guard.ron` gates it. Every decision is logged. |
| The classifier blocks too much | The 3-in-a-row and 20-total pause asks you once with Allow once, and the task goes on. Track the block rate in the eval. |
| A task leaves your window on an agent workspace | Take over in the notification and the orb. Space Control shows the workspace with Suja's tag. |
| A Node runtime only for `suja-agent-host` | It is a separate package that depends on `nodejs` (decision 10). The base install has no Node. |
| An SDK does not work through the secrets proxy | Test each one in S4. If one fails, sujad gives that host a short-lived scoped key from `proxy_session`, not the stored key. |

---

## 5. Decisions (2026-11-29)

1. **Who does what.** A local base model always runs and handles speech, turns and suggestions. Desktop tasks go to Claude (Agent SDK), Codex (Codex SDK) or other models (OpenAI Agents SDK) through `suja-agent-host` (§2.8).
2. **Without the VCE.** The overlay still opens with the smaller pack (§2.5).
3. **Your open window.** It moves to a new agent workspace, and the agent works in it (§2.8).
4. **Saving keys from a dashboard.** Build it, with the consent dialog and a security review (§2.9).
5. **Fullscreen.** The overlay never opens over a fullscreen window (§2.7).
6. **Risky actions.** A guard like Claude Code's auto mode: the real auto mode for Claude tasks, and `suja-guard` for the others (§2.12).
7. **Secrets in images.** Opaque fill, not blur (§2.10).
8. **Your own coding agents.** Not covered. The pipeline covers computer use and Suja tasks only (§2.10).

9. **Guard model.** `claude-haiku-5-5`: auto mode supports it, and it costs much less per action. `eval/guard.ron` gates it. If it does worse than `claude-opus-5-5` on that eval, the default changes to Opus.
10. **Node.** The ISO has no Node. `suja-agent-host` ships as its own package, `suja-agent-host`, which depends on `nodejs`, so the base `suja` package stays without it.
11. **The context grant.** No default grant. The compositor asks you once (§2.5).
