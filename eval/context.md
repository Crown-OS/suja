# Replaying a terminal question

From the Suja workspace with the default local GGUF installed, run both commands.

```sh
cargo run -p suja --features local -- eval-context --cpu --raw eval/context.ron
cargo run -p suja --features local -- eval-context --cpu eval/context.ron
```

The raw run supplies the entire numbered transcript. The second run selects the most recent Cargo command and a single compiler summary. It preserves the original row numbers. It assumes a dollar prompt, plain text and a supported Cargo subcommand. If the latest command is ambiguous or unsupported, the selector supplies no evidence. The synthetic pack also omits text on denial or focus change in both runs. This test does not exercise compositor permissions, OCR, microphone input or playback.

The model receives a fixed question and synthetic evidence. The scorer keeps the expected answer separate. The model can propose tools but the probe cannot dispatch them. Each scene uses its own transcript. The scorer requires a matching crate name and one-based line number, or UNKNOWN when no answer is available. Tool requests, incomplete replies, model errors, timeouts and mismatches fail the run. The per-case clock includes prompt handling and generation. The first case can include prompt warm-up.

Use `context.ron` for development. The first independent suite, `context-independent.ron`, exposed stale answers and incorrect citations and became a regression set. The second suite, `context-holdout.ron`, was scored after the selector was implemented. Both are now public fixtures. Use fresh independent cases for new accuracy claims.

In the first CPU run with Qwen3-4B-Instruct-2507 Q4_K_M, raw and selected scores were 5/5 and 5/5 on development cases, 0/6 and 6/6 on the first independent suite, and 0/8 and 8/8 on the second. These small, repeated-format examples measure the combined selector and model. They do not establish general desktop accuracy.
