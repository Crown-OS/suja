# Parts of Vercel's agent-desktop to copy for Suja

Source: `vercel-labs/agent-desktop` at `0cb38a8` (2026-12-04), cloned to
`CrownOS/wt/suja-scratch/vercel/agent-desktop`. Paths below are relative to that clone.

`vercel-labs/ai-sdk-computer-use` is also cloned there. It is a Next.js demo that drives a VNC
sandbox with screenshots and xdotool. Suja reads the accessibility tree in Rust, so nothing in it is
worth copying.

## Where the parts go

Suja does not read AT-SPI itself. `suja-desktop` is a client of crownos-computer-use. Most parts
below make the daemon read and act better, and Suja gets the result through `snapshot` and `act`.
Each row names the target.

- **cu**: `crownos-computer-use` (`crates/sources/src/atspi.rs`, `crates/elements`, `crates/protocol`)
- **sd**: `suja/crates/suja-desktop`

## License

agent-desktop is Apache-2.0 only. CrownOS is MIT OR Apache-2.0. A copied file must keep the
Apache-2.0 notice and a line that says what we changed, and it cannot be offered under MIT. For
small parts, port the logic in our own words. Copy whole files only where the row says so.

## 1. Copy first

| # | Part | Files | To | Why Suja needs it |
|---|---|---|---|---|
| 1 | Web wrapper skip | `crates/linux/src/tree/walk/wrapper.rs`, logical depth in `tree/walk/walker.rs`, `walker_expand.rs`, `level.rs` | cu | A `section`, `panel` or `filler` with no name, value, id or action costs no depth. In VS Code at depth 10 this gives 386 nodes instead of 23 (`probes/linux/FINDINGS.md` L2-10, L2-11). Our walk has `MAX_DEPTH 40` and a 4000-node budget, which fills with wrappers. The S5 `.env` flow runs in VS Code. |
| 2 | Wait for a lazy Chromium tree | `crates/core/src/tree/renderer_accessibility.rs` (back-off from 25 ms to 400 ms), `crates/linux/src/tree/observe/readiness.rs`, `readiness_step.rs` | cu | VS Code shows 18 nodes for the first second and 386 after 3.3 s (L2-15). A snapshot taken too soon gives the model an empty window. |
| 3 | Read back after a write | `crates/linux/src/actions/write/text_write.rs`, `write_call.rs`, `mutation.rs`, `secure_write.rs`; doc `docs/solutions/runtime-errors/an-atspi-write-that-returns-success-has-not-changed-anything.md` | cu | `SetTextContents`, `InsertText` and `DoAction` can return success and change nothing in every toolkit. `mutation.rs` maps each D-Bus error name to "nothing sent", "retry" or "read first". `act` can then return `Failed` with a reason, and `type_text` in `session/elements.rs` does not need its 1 s sleep and diff to guess. `secure_write.rs` keeps the value out of errors and read-backs, which `type_secret` needs. |
| 4 | Effect witness | `crates/core/src/actions/effect_witness.rs`, `witness_change.rs`, `target_witness.rs`, `focus_witness.rs`, `window_witness.rs`, `observed_effect.rs` | cu, then sd | Before and after a click it reads the target state, the focus and the window list. It reports only a change that both reads saw: selected, focus arrived, new surface, new window. This gives `StepOutcome::changed` a fact instead of a text diff, and the completion check in `check.rs` gets better evidence. |
| 5 | UI event diff for waits | `crates/core/src/wait/signals.rs` (`diff_signals`), `signal_baseline.rs`, `signal_completeness.rs`, `ui_event.rs`, `deadline.rs` | sd (with the window list from cu) | Suja waits with fixed sleeps: `SETTLE` 600 ms in `session/windows.rs`, 250 ms polls in `session/launch.rs`. A baseline and a diff of windows, focus and surfaces lets it stop as soon as the dialog opens, and say "no window opened" when nothing came. |
| 6 | Table collapse and column hints | `crates/core/src/snapshot/grid_collapse.rs`, `hints.rs` | sd (`view.rs`) or cu (`elements/render.rs`) | A table becomes one line with its row count until the model asks for its cells. Splitter children get "column 1 of 3". Both keep the text short for the 4B base model. About 50 lines. |

## 2. Port the design, not the code

These parts sit on agent-desktop's own types (`AdapterError`, `LocatorField`, sessions). Read them
and write the same rules in our types.

| # | Part | Files | To | Why |
|---|---|---|---|---|
| 7 | Actionability checks | `crates/core/src/actionability/gates.rs`, `evaluate.rs`, `stability.rs`, `occluder.rs`, `receives_events.rs` | cu | Before a click, check visible, enabled, bounds stable over two reads, and not covered. A failed check names the reason ("hidden", "disabled", "moving"), so the model does not click three times and hit `SAME_CALLS`. |
| 8 | Error codes with retry advice | `crates/core/src/response/retryability.rs`, `recovery_hint.rs`, `delivery_disposition.rs`, `error_code.rs` | cu (`ActOutcome`), sd | Each failure says whether a retry is safe and what to do next ("snapshot again", "read the field first"). `ActOutcome::Failed(String)` has no such field today. |
| 9 | Read outcomes | `CONCEPTS.md` "Read Outcomes"; `docs/solutions/runtime-errors/an-atspi-error-name-is-not-proof-an-object-is-gone.md` | cu | Split a failed AT-SPI read into: absent, retry, element gone, or terminal. Our walk treats them the same, so one slow node can end a snapshot. |
| 10 | Accessible name precedence | `crates/core/src/tree/accname.rs`, `name_evidence.rs`, `name_slot_status.rs` | cu (`elements`) | One ranked order for name sources. If a stronger source fails to read, the name is "unknown" and not the weaker value. This stops wrong labels in `guard.rs`, which matches button names such as "Send". |
| 11 | Menus and popups | `crates/linux/src/system/menu/menu_popup.rs`, `crates/linux/src/tree/menu/`, `crates/linux/src/tree/surfaces/` | cu | GTK and Chromium menus open as separate top-levels. Without this, a click that opens a menu shows "Nothing in the window changed." |
| 12 | Combo box select and scroll into view | `crates/linux/src/actions/select/`, `crates/linux/src/actions/scroll/scroll_into_view.rs`, `scroll_plan.rs` | cu | Settings pages use combo boxes. Scroll into view replaces the fixed `SCROLL_PER_PAGE` guesses in `session/elements.rs`. |
| 13 | Partial snapshot marks | `CONCEPTS.md` "Partial Observation"; `crates/linux/src/tree/walk/walk_counts.rs`, `walk_limits.rs` | cu, sd | When the budget ends, mark the cut nodes and say how many children are hidden. The model then knows to scroll or drill instead of thinking the element is not there. |

## 3. Reference only

| # | Part | Files | Use |
|---|---|---|---|
| 14 | Linux probe results | `probes/linux/FINDINGS.md` | Measured AT-SPI behaviour for GTK3, GTK4, Qt 6, Chromium, Firefox and VS Code. Two results to act on in cu: `Properties.GetAll` is 3x faster than single `Get` calls (L2-6), and reads 128 in flight are 2.5x to 3.5x faster than a sequential walk (L2-5). GTK4 `Cache.GetItems` reads a whole app in 17 ms against 119 ms (L2-7). agent-desktop measured this but does not use it. |
| 15 | Lessons learned | `docs/solutions/runtime-errors/*.md`, `docs/solutions/best-practices/playwright-grade-desktop-reliability-2026-06-02.md`, `chromium-readable-tree-with-inactive-ax-actions.md`, `a-wait-for-closed-right-after-the-opener-is-satisfied-falsely.md` | Copy into `crownos-computer-use/docs/references/` with the license note. |
| 16 | Agent skill text | `skills/agent-desktop/SKILL.md`, `skills/agent-desktop-linux/SKILL.md` | Ideas for `suja-desktop/src/prompt.rs` and for the `crownos-computer-use` skill. Keep Suja's prompt short for the base model. |
| 17 | Trace viewer | `crates/core/src/trace/` (HTML report) | Later: one HTML file per task from `Report`, for debugging failed tasks. |

## 4. Do not copy

| Part | Reason |
|---|---|
| `crates/macos`, `crates/windows`, `crates/ffi`, `npm/`, `src/cli*`, `src/dispatch` | Other platforms, the C library and the CLI. |
| `crates/linux/src/system/x11`, `input/x11` | CrownOS runs Wayland only. |
| `crates/linux/src/input/wayland` (RemoteDesktop portal), `input/physical` | crownpositor has its own injector and agent cursors. |
| `crates/core/src/cursor_overlay`, `crates/linux/src/system/overlay` | Agent cursors and the glow come from the agent workspace work. |
| `crates/core/src/sandbox` | Agent workspaces do this. |
| `crates/core/src/refs`, `storage`, `session`, `locator/live_locator` (about 10,000 lines) | Refs that live on disk across processes and re-identify an element in a new tree. Our snapshots live in the daemon, and a stale ref tells the model to look again. Too large for what it gives. The "Stable Text Identity" rule in `CONCEPTS.md` can help `find_again` in `session/elements.rs`. |
| `crates/linux/src/input/clipboard` | `suja-context` reads the clipboard with `wl-paste`. |
| `crates/linux/src/notifications` | It reads the GNOME Shell notification UI. CrownOS has crownotify. |
| `crates/linux/src/system/capture`, `focus`, `window`, `tray`, `display`, `launch` | The compositor and `crates/windows` in cu do these. |
| `src/mcp` | cu has its own MCP server. |

## Order

1. Rows 1 and 2 in cu, then test VS Code and Chromium in a nested crownpositor.
2. Rows 3 and 8 together: `ActOutcome` gets a reason and retry advice.
3. Rows 4 and 5, then remove the fixed sleeps in `suja-desktop`.
4. Row 6 in `view.rs`, then run the desktop task tests in `tests/tasks.rs`.
