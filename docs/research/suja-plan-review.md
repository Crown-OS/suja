# Review record for Suja and visual context

On 20 December 2026, Claude Code 2.1.346 reviewed the [plan](../suja-visual-context-plan.md) in five separate sessions. The [evaluation protocol](../suja-visual-context-evaluation.md) was included from round 2. Each invocation reported `claude-opus-5-5`. The reviewer received document text with tools disabled. Its verdict covers the plan. No product benchmarks or code tests were run.

| Round | Verdict | Main finding and response |
|---|---|---|
| 1 | Revise | The original scope mixed immediate assistance, durable memory and provider changes. Split releases, budget voice stages, isolate permissions and define paired comparisons. |
| 2 | Accept with changes | Protect existing installs and deleted records across rollback. Freeze eligibility and publish excluded workload share. Separate matched comparisons from native provider behavior. |
| 3 | Accept with changes | A pre-A system could restart the old collectors. Add a minimum supported package pair, persistent user masks and forced downgrade tests. |
| 4 | Accept with changes | Check activation routes outside systemd. Leave inert legacy settings and move existing history offline. Test that no fresh database appears. |
| 5 | Accept as plan | The outstanding upgrade conditions were resolved. The reviewer found the evaluation protocol sufficient to measure progress against leading systems. |

During implementation, inventory any timer, path and generator activation, verify D-Bus precedence and test legacy configuration parsing on each supported rollback image.

The first feasibility check is whether short Pocket TTS clauses can deliver the proposed 300 ms synthesis allocation without losing intelligibility. Other open experiments include the 6 GiB total memory budget, evidence selection within 192 tokens and the gap between local models and external references. Report results by task family and hardware tier.

## Measurement review

A separate Opus 5.5 session reviewed the measured outcomes after implementation. It accepted the narrow synthetic voice-to-terminal demonstration. It rejected extrapolation to human latency, automatic turn-taking, real vaults, battery performance, upgrades or commercial parity. See the [local results and exclusions](../benchmarks/local-milestones.md).

## Offline history transfer

Claude Code Opus 5.5 identified two recovery risks. An old client could recreate the source after a crash. A retry could then discard the only approved copy. Also, verification after a schema upgrade did not compare row counts with the source. The engine now records approval when it moves the source into the staging directory. A retry stops if a new source appears. The engine checks the counts of all original tables after the upgrade. Counts alone cannot detect a change to a field. The tests also check sample values and deletion behavior.
