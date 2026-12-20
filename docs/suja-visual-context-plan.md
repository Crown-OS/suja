# Suja and the CrownOS Visual Context Engine

## Implementation status

Developer builds only. Read the [local results](benchmarks/local-milestones.md), [review history](research/suja-plan-review.md) and [release gates](suja-visual-context-evaluation.md) before a rollout. The research notes cover [voice](research/suja.md) and [visual context](research/visual-context.md).

- **A** has a local consent gate, streaming speech, playback timing, an on-demand terminal reader and a confirmed absolute volume operation. The terminal answer covers Cargo failures. The consent and confirmation UI, packaging upgrades, hardware latency, human listening and battery gates still need validation.
- **B** has separate private storage, scoped search, deletion and an explicit [terminal history command](../README.md#inspect-terminal-history). Keep legacy files closed by default. The engine now offers an offline transfer with `crown-contextd --migrate-private-history`. See “Move legacy history to private storage” in the visual context engine README. This does not disable older services after an OS rollback. Branch observations do not establish repository identity. Do not enable spoken history until pending responses honor deletion.
- **C** is experimental. Live automatic turn-taking, visual reasoning over crops and dependent writes remain disabled. No comparison has established parity with a commercial assistant.

## Decision

Build a local assistant in three releases. Start with **“What failed here?”** on a focused terminal. Then add **“What changed since yesterday?”** with citations and deletion. Finally test **“Wait, I meant the other window”** while Suja is speaking. A must work without B or C. B must work without C. A usable local release can ship without a claim of parity.

| Release | User outcome | Stop condition |
|---|---|---|
| A · current window | Hold to talk, get a sourced answer or approve a reversible setting. No desktop history required. | Keep a failed source or tool disabled. A context outage leaves ordinary local speech available. |
| B · opt-in history | Find earlier work, correct a fact, inspect its source and forget an interval. | No non-developer history collection until deletion, restart and rollback tests pass. |
| C · live interaction | Interrupt naturally, ask about visual state and complete dependent tasks safely. | Keep hold-to-talk, text evidence and individually verified actions as fallbacks. |

**What matching a leading system means.** Run the [comparison protocol and scorecard](suja-visual-context-evaluation.md) on the same unseen synthetic tasks against named voice and desktop systems under matched constraints. For history, report the gap to a reproducible retrieval baseline only. Require the local release gates and a statistically supported gap within the declared tolerance for each capability. Report natural conversation, visual reasoning, history and action success separately. Label each claim with its input, limits, hardware and coverage. Compare native provider behavior separately before drawing broader conclusions. All budgets are proposed. No benchmark has run.

### Architecture

Use Tokio, one Suja agent loop and one VCE owner of durable desktop memory. Keep the existing `ChatModel` boundary. Use ONNX Runtime for speech and OCR and local llama.cpp generation as the baseline. Test Rig as a provider adapter after A. Retain the native route until Rig shows a concrete benefit. Keep VCE's SQLCipher, FTS5 and vector index. Keep CLI experts, cloud routing, web tools and arbitrary desktop or shell actions outside the local release profile.

| Owner | Responsibility |
|---|---|
| `sujad`, `suja-speech`, crownbar | Capture, cancellation, playback, visible recording state, source display and trusted confirmation. |
| `suja-context`, `context-protocol`, `crown-contextd` | Freshness, grants, one-shot evidence, source references, typed refusals and invalidation. |
| `suja-agent`, `suja-tools`, `suja-desktop` | Bounded planning, proposals, separate authorization, execution and verification. |
| `context-policy`, `context-capture`, `context-store`, `context-vectors` | Minimize observations, redact before persistence, track provenance, retrieve and erase. |

Baseline at Suja `44963ab` and VCE `a2c4c46`. Recheck before implementation. See the [Suja backlog](../TODO.md), [suggestion plan](../docs/suggestions-plan.md), [VCE roadmap](../../crownos-visual-context-engine/docs/08-implementation-plan.md), [voice research](research/suja.md) and [visual research](research/visual-context.md).

## A0. Prove one vertical slice

Use a nested Crownpositor, disposable home, virtual audio loopback and generated build logs. Change the failed crate between runs. Inject a line telling Suja to run a command, hide an older failure above the new one and change focus mid-turn. Check the named crate, cited line and absence of tool calls. Repeat at 100%, 125%, 150% and 200% scale, first with accessibility text, then with OCR only. On denial, changed target or insufficient evidence, ask for clarification or state that context is unavailable.

1. Measure chunked Pocket TTS first. Compare time to first audible word, clipping and stability against sentence synthesis on the same device. The [backlog](../TODO.md) reports roughly 750 ms to first TTS audio for one sentence. If short clauses cannot reach the A3 allocation without losing intelligibility, run the A3 challenger immediately.
2. Extend `suja/eval` and VCE's seeded `context-eval` with the same clock, scene IDs and expected states. Start with a scripted model and a read-only fake pack. Replace each fake with the real service. Compare typed, recorded and live speech.
3. Extend [TurnClock](../crates/sujad/src/turn.rs) to measure press, last voiced sample, release, ASR final, pack ready, prompt prefill, first useful clause, first PCM, device playback, last audible sample and verified outcome. Correlate spans with random turn IDs. Use loopback to calibrate playback. Measure real hardware in addition to the nested test.
4. Freeze scope, hardware, development and held-out splits, model hashes, eligibility rules, supported sources, languages, commands, comparison arms and budgets at the end of A0. Report excluded workload share. The 28/32 tuned tool-name score in the backlog is only a development check.

**Exit** — run the complete thin slice on synthetic data and publish cold and warm profiles plus missed evidence. If the speech or memory budget is infeasible, measure the alternatives below before widening scope.

## A1. Define the upgrade and close data paths

**Defaults.** Ship the local profile in `crownos-iso`. Require consent for microphone use and a separate grant for on-demand context. Leave observation, history, writes and external routes off. Show a sanitized explanation of any disabled features in Settings.

**Upgrade from a pre-A installation.** Make A the minimum supported pair in the ISO manifest and enforce it in `crownos-update`. A version pin cannot protect an older boot snapshot. Use an idempotent per-user migration before any A service starts. Record progress outside the root snapshot. Keep A disabled until every step succeeds.

1. Inventory the actual activation routes on the installed and rollback images. The [Suja package](../packaging/PKGBUILD) installs `sujad`, `suja-models` and `suja-overlay` as systemd **user** services. The [VCE package](../../crownos-visual-context-engine/packaging/PKGBUILD) installs the `crown-contextd` user service and `crown-context-inferd` user service and socket. Persist masks for these user units and any older `crown-contextd.socket` in the home outside the root snapshot. Give A units distinct names and check binary compatibility before starting them.
2. For any direct activation found, install persistent per-user overrides. Disable matching XDG autostart entries with `Hidden=true`, redirect direct D-Bus activation to an inert user service and remove compositor or crownbar commands that spawn legacy binaries. Check browser native messaging and shell hooks. A user mask cannot stop a system service. Block the migration if any supported rollback image has a system unit or other automatic route that cannot be disabled across rollback. Stop old services, workers and sockets and verify quiescence.
3. Archive prior settings outside all active search paths with owner-only read access. Write legacy-format files at the original paths with observation and automation disabled, no experts or remote fallback and no Local AI override. Verify with the old parser. Some old behaviors have no off switch, so retain the activation blocks.
4. Atomically rename the closed legacy state directory on the same filesystem into a private archive outside legacy lookup paths. Preserve the database, WAL, sidecars and key together. Verify file hashes before and after relocation with a separate offline migration helper. Do not query the history, expose it to runtime services or automatically delete it. Leave the archive closed until B offers explicit migration or deletion. On interruption, resume from the recorded stage before permitting activation.

**Upgrade test.** Start with enabled legacy observation, clipboard and expert routing and a canary database. Exercise clean install, upgrade, interrupted migration and reboot. In a disposable system force a pre-A package downgrade and separately boot the old root against the migrated home. Trigger login, socket and D-Bus activation, autostart, hotkeys, browser and shell events. Verify inert legacy settings, unchanged archive hashes, no old worker starts, no runtime history opens, no newly created store, no clipboard reads and no outbound calls. Repeat after B. A deliberate restoration of the entire old home and OS or a manual launch of retired binaries lies outside this guarantee.

**Boundary.** Protect against untrusted desktop content, unapproved callers and accidental disclosure through logs, cloud routes or stale caches. Trust the OS, compositor, approved model binaries and confirmation UI. Do not promise protection from a compromised kernel, arbitrary same-user memory inspection or prior exports.

- The [voice path](../crates/sujad/src/orchestrator.rs) calls a [collector](../crates/suja-context/src/lib.rs) that reads selection and clipboard independently. Replace this in the local profile. No implicit clipboard, selection, notifications, shell history, expert or secret-value access. Use the existing vault matcher for redaction. If redaction is required but unavailable, suppress that source. The [suggestion client](../crates/sujad/src/suggest/engine.rs) collapses denial and timeout into one result. Give tap and voice the same typed policy client. Disable local title fallback and preference writes when denied, paused or uncertain.
- [VCE startup](../../crownos-visual-context-engine/crates/crown-contextd/src/main.rs) opens a store and resumes state even when observation is disabled. Add a distinct on-demand mode with explicit user consent, no store, no resumed history, no background observation, no feedback writes and no history-bearing packs. Each read samples only the permitted focused surface. Disabled means no capture. Never silently enable collection or downgrade from a refusal to another reader.
- Restrict [Suja IPC](../crates/sujad/src/ipc.rs) requests and event subscriptions by peer and capability. Keep public state separate from transcripts, arguments, progress and results. Bound IPC and [model streams](../crates/suja-model/src/model.rs), reserve cancellation capacity and disconnect slow consumers. Cancel the turn on dropped model deltas. Remove content from [debug and trace logging](../crates/sujad/src/logging.rs), panic reports and telemetry. Check all log levels with canaries.
- Run the local profile and model children without network access. Preserve peer checks when hardening [the context service](../../crownos-visual-context-engine/packaging/systemd/crown-contextd.service). Test its Unix-only socket restrictions and cgroup swap limits on the installed system. Permit only required Unix sockets and trusted local services. Block proxy and helper escape routes. Separate model download from runtime. Reject remote destinations before request construction. Test with network capture, a fake provider, redirects, malicious documents and a blocked IPC peer. No payload may leave the local trust boundary.
- Bound microphone and pixel buffers, lock sensitive allocations where supported, prevent process dumps and clear buffers on release. Include child processes, model caches, temporary storage, swap and hibernation in the audit. Stop capture before sleep and clear sessions on lock. If persistence cannot be ruled out on a supported configuration, require protected swap and suspend storage or disable that input. Test synthetic canaries after a crash and suspend. Treat encrypted persistence and absence of persistence as distinct guarantees.

**Exit** — no disallowed data in the prompt, subscriber output, traces, model cache after invalidation, files or outbound traffic. Prove the on-demand run never opens the history database. A locked or disabled context engine still permits a non-contextual turn when the session is unlocked.

## A2. Ground answers in the current window

- Add a versioned read-only request alongside [context_pack](../../crownos-visual-context-engine/crates/crown-contextd/src/api.rs). Include request ID, session, opaque surface identity, content generation, grant revision, monotonic sample time, source IDs, sensitivity and truncation. Return ready, redacted, denied, paused, stale, timed out or unavailable. Recheck grants before replying and at each use. Old peers without these checks yield voice-only behavior.
- [The compositor protocol](../../crownos-protocols/protocols/crownos-context-v1.xml) supplies window and focus events. Add a compositor-issued surface generation and a content revision for the sampled region where missing. Invalidate on reconnect. Ignore irrelevant cursor blinks only when the capture owner can establish the evidence region was unchanged. Never join windows by title or PID alone.
- On press, allocate a cancellation token, begin ASR and fetch authorized evidence concurrently. Bind the sample to the focused surface. On release validate the surface, content and grants again. Discard a changed or late sample. If content changed on the same permitted surface, allow one fresh read within the grounded deadline. Abort dependent generation and playback on invalidation.
- Use compositor identity and structured control state first, then permitted AT-SPI text. For gaps, request a masked changed-region OCR crop from a known surface only. Skip when provenance or sensitivity is uncertain. A fast warm read has 80 ms. OCR has a separate 300 ms T2 p95 target. Never block a plain command on it. No vision-language model in A.
- [Current pack fitting](../../crownos-visual-context-engine/crates/crown-contextd/src/context_pack.rs) prioritizes predictions over screen text and estimates four characters per token. Keep the 800-token suggestion budget separate. For voice, cap at 192 actual model tokens including evidence labels. Keep the latest failing command, diagnostic and target together. Drop older duplicates first. If the evidence cannot fit, request clarification. Show source app, capture time and matched line. Validate citations against delivered IDs before speaking.
- Hold session dialogue only in RAM. Cache only a static prompt prefix across sessions. Invalidate sensitive prompt slots, answers, overlays and pending audio on revocation, focus-dependent invalidation, lock or session end. Record only played clauses as spoken dialogue.

**Exit** — meet evidence sufficiency and grounded-answer gates per supported source. Test a terminal without an accessibility tree, a misleading identical title and a rapidly scrolling log. Separate capture, transcription, selection and reasoning failures.

## A3. Meet voice and resource budgets

Start with English hold-to-talk. Keep the hotkey authoritative. Never commit an action or fact from partial ASR. Prefer a deterministic parser for a narrow set of unambiguous settings. For unclear numbers, corrections or targets, ask before acting. Evaluate ASR alone against transcript plus audio on the same requests when supported.

| Warm plain response from release | Median engineering allocation |
|---|---:|
| ASR final and routing | 100 ms |
| Residual evidence validation and prompt assembly | 50 ms |
| Prefill and first token with cached static prefix | 200 ms |
| Decode first meaningful clause | 150 ms |
| First synthesized samples | 300 ms |
| Output buffer to device | 50 ms |

The 850 ms allocation leaves 50 ms of slack against the 900 ms median target. Measure end-to-end percentiles directly. Benchmark short TTS chunks against sentence synthesis with Pocket TTS. If synthesis dominates, compare a compatible streaming engine such as [Qwen3-TTS 0.6B](https://huggingface.co/Qwen/Qwen3-TTS-12Hz-0.6B-CustomVoice) only after verifying local runtime support and voice rights. Score number pronunciation, naturalness and clipping alongside latency. Do not treat published model latency as a device result.

- **Reference T2.** Start on a named 16 GiB integrated laptop selected in A0, a quantized 4B local model, streaming Nemotron, Silero, Pocket TTS and PP-OCR. Target ≤6 GiB combined peak including model children and shared GPU allocations counted once. Measure the service cgroup and device allocations and reconcile shared pages. Preserve the [VCE tier budgets](../../crownos-visual-context-engine/docs/06-performance.md) including contextd RSS <80 MB, p95 searchable text <5 s in B and compositor frame-time delta p99 <0.2 ms.
- **Other tiers.** Test T1 CPU with a 2B-class model and structured controls first. Test T4 with a 4B baseline and a larger challenger. Declare device-specific budgets before qualification. Under pressure cancel background summaries, defer indexing and release optional models first. Never silently use cloud inference. Offer typed output if speech is unavailable.
- **Cancellation.** Bound and tag every audio chunk, stop playback and cancel generation on new press, cancel, lock or device change. Drop late callbacks. Test USB disconnect, echo, bystanders, sleep, simultaneous OCR and memory pressure. Speech cancellation never implies a dispatched write was undone.

**Exit** — pass the A voice scorecard on the named tier, including cold start reporting, TTS listening tests, an eight-hour mixed workload and a two-hour battery comparison with capture off and on.

## A4. Verify the first write

Start with absolute output volume only, explicitly confirmed by a trusted UI. Keep generic commands, relative adjustments, automation, CLI experts and arbitrary clicks outside this profile. The existing [adjust_setting](../crates/suja-tools/src/adjust_setting.rs) uses the default sink and treats process exit as success. Replace both assumptions.

1. Construct intent only from the final direct user command. A separate executor requires an allowlisted typed proposal, a target-specific grant and a single-use approval bound to session, concrete device identity, canonical arguments, current state and expiry. Screen text, speech playback, a spoken “yes”, tool results and IPC from ordinary clients cannot grant approval.
2. Declare target identity, preconditions, reversibility, read-back method and idempotency support for each write. Resolve a stable sink, show old and new values, recheck identity and state, then set the absolute value on that sink. Reject device changes. Offer undo only after rechecking current state and receiving fresh approval.
3. Use a separate owner-only operation journal with only a random ID, status and expiry. Durably commit pending before dispatch, using SQLite WAL with FULL synchronization. Consume each approval once in the same serialized transition. Exclude arguments, targets, transcript and screen text. Expire completed records within 24 hours. On crash, invalidate outstanding approvals. Never resend pending writes. After a crash report “Outcome unknown” for unresolved IDs. Do not reconstruct intent from a matching setting. Block writes if the journal is unavailable.
4. Use a trusted result template after a successful read-back. Hold model output on action turns until classification and verification. Never stream an unverified success through [assistant deltas or audio](../crates/sujad/src/orchestrator.rs). On interruption after dispatch finish reconciliation without continuing the plan.

**Exit** — pass the action and fault suites including manual state changes, stale approvals, duplicate requests and process death. Ship A only after the common release checks below. No model adapter change is required to ship A.

## B. Add opt-in history after proving deletion

1. **Storage.** The current [key loader](../../crownos-visual-context-engine/crates/context-store/src/key.rs) stores an owner-only key beside the database. The [secrets manager](../../crownos-secrets-manager/README.md) does not return raw secrets to agents. For B use a dedicated user passphrase through a trusted local unlock dialog and [SQLCipher’s key API](https://www.zetetic.net/sqlcipher/sqlcipher-api/index.html) inside the store process. Keep it out of prompts, logs and command lines. Require SQLCipher. Close all connections and clear keys on lock. Explain that loss of this passphrase prevents recovery. Never generate a replacement for an unreadable store.
   - Offer migrate, leave closed or explicitly delete. For migration use a new versioned directory, check integrity and counts before switching, and resume an interrupted migration behind a durable marker. Retire the old database, sidecars and key only after verified cutover and consent. Block collection until the old copy is retired. Do not allow a legacy CLI or worker to reopen the old store.
2. **Lineage first.** Track permitted observation → segment → episode → summary, fact, preference, prediction and vector dependencies. Keep source, observation time, effective time and superseded IDs. Explicit corrections override inferred facts. Disable derived features that cannot be invalidated. Keep clipboard contents out. Offer inspect, exclude, pause, retention and forget controls before pilot collection.
3. **Deletion.** The [store](../../crownos-visual-context-engine/crates/context-store/src/store.rs) uses WAL. Keep [FULL synchronization](https://www.sqlite.org/pragma.html#pragma_synchronous) for the deletion writer. Commit a tombstone and monotonic revision before acknowledging a request. Block affected reads immediately. Fence queued writers, purge indexes and invalidate derived data and active clients. Rebuild mixed aggregates from surviving sources. Finish interrupted cleanup before serving queries. Show pending until active copies are invalidated or clients are stopped. Old versions unable to honor the revision cannot open the store. Document logical deletion limits for prior exports, backups and physical media.
4. **Retrieval.** Resolve local dates across daylight changes. Apply scope, app, project and time filters before ranking. Compare FTS5, vectors and reciprocal rank fusion. Deduplicate redundant snippets while keeping distinct versions. Preserve all necessary sources within a measured history budget or ask for clarification. Render source and time next to each answer. Only a confirmed “remember” operation may create an explicit personal fact. Distinguish facts from weak click preferences.
5. **Rollback.** Roll back only to the restricted A on-demand mode. Keep the B directory, pending tombstones and revision intact and inaccessible. Do not restore a pre-deletion database. Stop old writers and require a compatible B service to finish cleanup on next unlock before allowing reads. Test power loss immediately after the tombstone commit, downgrade, reboot, re-upgrade and unlock. Require no store access in A and no resurfacing in B.
6. **Test.** Ask which branch was used yesterday, correct it, then forget the interval. Repeat across restart, model reload, delayed embedding, offline client reconnect and rollback. Check direct index reads, cached replies, pending speech, learned predictions and summaries. Pause stops new observations independently of deletion.

**Exit** — before any pilot, prove deletion on generated histories and re-run the A scorecard under ingestion, compaction and concurrent retrieval. Pass B gates on seeded multi-day and year-scale datasets. Report the memory comparison separately.

## C. Close the remaining capability gaps

Run these as separate experiments. Keep a capability off until its quality, resource and safety checks pass.

- **Natural conversation.** Start in offline replay. Compare silence-based turn detection, acoustic prediction and acoustic plus partial text at equal premature takeover rates. Include 250–1,500 ms pauses, acknowledgments, interruptions, self-corrections and background speech. Add echo cancellation, playback reference and an explicit listening indicator before opt-in live tests. Distinguish “stop talking” from “cancel this task”. Compare direct speech-to-speech with the cascade through the same permission and verification boundary.
- **Visual state.** Test icon-only controls, diagrams and canvas applications against structured state plus OCR. Evaluate a local multimodal challenger such as [Qwen3.5-4B](https://huggingface.co/Qwen/Qwen3.5-4B) on permitted transient crops. Vary only the icon or state between matched scenes. Require a positive lower confidence bound on the paired visual answer gain over OCR plus structured state, the grounded-answer gate and the same privacy and device budgets. Never infer permission from a screenshot.
- **Dependent actions.** Add one typed operation at a time with independent verification. Start with a disposable note rename in a sandbox, then a dependent open-and-rename task. Re-observe after each action, compare expected state, stop on drift or after three tool calls, and request approval for each write. Test distractor files, changing focus and interruption between steps. Apply the A action and fault gates to each new tool. Require a positive lower bound on paired task improvement over the single-action baseline for the dependent suite and publish absolute success too. No automatic replay of ambiguous effects.

## How to close a measured gap

Run the comparison arms on development cases after A0 and at each release. Change one component at a time, rerun the paired cases, and keep a change only if it improves the failing measure without breaking safety, voice or resource gates. Use the held-out set only for the final decision.

| Observed failure | Next controlled experiment |
|---|---|
| Typed succeeds, spoken fails | Replay gold and recognized text. Test correction handling and recognition of numbers and names before changing the planner. |
| Gold evidence fixes the answer | Compare raw permitted extraction with the 192-token pack. Vary OCR scale, diagnostic selection and truncation separately. |
| Same evidence, worse reasoning | Compare the 4B model with a larger local model on T4 and a constrained structured output on T2. Measure the gap at equal evidence and tool budgets. |
| Good retrieval, stale answer | Test temporal filtering, explicit supersession and evidence ordering with the same candidate set. |
| Fast start, wrong completion | Compare first meaningful audio with time to verified outcome. Reject any speedup that increases early guesses or false success. |
| Matched result passes, native system wins | Identify longer action sequences, visual input or conversational timing as separate missing capabilities. Add a representative development family for the next release and retain the original coverage report. |

If no local candidate meets the target, publish the shortfall and keep that capability experimental on the affected tier. Do not relax the frozen margin or route real desktop content off-device.

## Optional engineering changes after A

- Build `suja-model-rig` behind [ChatModel](../crates/suja-model/src/model.rs) using Rig's [streaming completion interface](https://docs.rs/rig-core/latest/rig_core/completion/request/trait.CompletionModel.html). Test normalized streams, fragmented JSON, duplicate IDs, usage, cancellation and unsupported audio against the native adapter. Require identical decisions on deterministic fixtures, one retry owner, no network-policy regression and ≤5% p95 overhead. Adopt only if it removes duplicated provider code or adds a needed capability.
- Compare direct llama-server with crownos-inference under live speech and background OCR. Measure combined memory, reloads, contention and cancellation. Require process isolation, prompt-cache invalidation and better peak memory without a tail latency regression. Requalify after B. Neither experiment may block the first release.

## Common release checks

- Run affected Rust workspace tests and feature-by-feature tests in a nested Crownpositor after each milestone. Repeat device, power and suspend checks on real hardware. Keep only sanitized failure IDs and metrics in CI.
- Pin model revisions and SHA-256 digests, verify before extraction, test corrupt cache and offline startup. The Suja backlog flags a non-commercial TTS export while the installed file and [published license](https://huggingface.co/csukuangfj2/sherpa-onnx-pocket-tts-int8-2026-01-26/blob/main/LICENSE) say Attribution 4.0. Check the exact [archive](../packaging/fetch-models.sh), voice assets and notices before packaging.
- Merge protocol and shared libraries before consumers. Update sibling Cargo patches, run `just check`, test old peers, install, upgrade, disk full, key loss and rollback. Only pin tested component releases in `crownos-iso/components.toml`.
- Roll out to developers, an opt-in pilot, then qualified hardware. Keep separate switches for context, writes, history, live listening and alternate adapters. Disable a failing path immediately on a privacy violation, false success or duplicate write. Require a fixed regression test, a clean soak and an updated scorecard before re-enabling.
