# Desktop visual context

Start with a local, opt-in index of permitted screen text, window identity and time intervals. Keep a link from each result to the observation that supports it. Test whether visual evidence helps with questions that text cannot answer before retaining any screen images. These are proposals for CrownOS. All results below come from the cited studies.

## Protect content before indexing

- [WebPII, Table 1](https://arxiv.org/pdf/2603.17357#page=7) tested on completed forms from a held-out company. WebRedact scored 0.753 mean average precision at 50% box overlap. LayoutLMv3 scored 0.357. A matching box can still expose part of a value. Exclude protected windows before capture where possible. Skip a frame if the compositor cannot establish which surfaces contributed to it.
- [GUIGuard v1, text matching method](https://arxiv.org/html/2601.18842v1) accepts text matches with 90% character coverage in either direction to allow for OCR errors. This test does not require the characters to appear in order. Check visible fragments and crops as well as exact strings when testing for leaks.

In a nested crownpositor, use synthetic identifiers in a protected window, its title, a notification and a partly filled form. Move them across output boundaries, switch workspaces and lock the session. Fail the run if protected pixels reach inference or if any identifier survives in logs, thumbnails, extracted text or search results. Trace derived vectors by observation ID. Delete an allowed interval during indexing, restart the service and check that queued writes cannot restore its records or vectors.

## Read the screen

- [PP-OCR, Table 3](https://arxiv.org/pdf/2009.09941#page=8) reduced the detector head from 256 to 96 channels. Model size fell 41% with a small loss in detection quality. Test small fonts separately. A missed text region never reaches the recognizer.
- [TrOCR, Tables 4–5](https://arxiv.org/pdf/2109.10282#page=6) reported 4.22% character error at 8.37 sentences/s for its small model and 2.89% at 4.37 sentences/s for its large model on IAM handwriting. Repeat the comparison on desktop crops. Score exact file paths and error codes alongside character error.
- [ScreenAI, Table 4](https://arxiv.org/html/2402.04615v1) found up to about 5% improvement on several question-answering tasks with OCR during fine-tuning and inference. Test the same questions with and without OCR input. Include OCR time in latency.
- [SeeClick, Table 1](https://arxiv.org/html/2401.10935v1) located 72.7% of desktop text targets and 26.4% of desktop icons or widgets on ScreenSpot. This measures target location. Test interpretation separately by changing only a mute icon or checkbox state while keeping its label fixed.

Replay identical windows at 100%, 125% and 200% scale in both themes. Label text regions, strings and control states independently. Count missing regions, transcription errors and incorrect state answers separately.

## Find a previous screen

- [Dense Screenshot Embedding, Tables 1–2](https://arxiv.org/pdf/2406.11251#page=7) beat CLIP by 11.1 points in top-1 accuracy on Natural Questions and 12.6 points in nDCG@10 on SlideVQA. These document collections do not test near-identical successive windows. Compare text search, visual search and combined rankings on repeated edits.
- [Screenshot or Text Memory for GUI Agents?, Table 2](https://arxiv.org/pdf/2612.16433#page=7) found 88% first-action accuracy with all screenshots versus 12% with OCR on coarse visual choices in live episodes. This controlled choice task does not establish the value of permanent history. Compare temporary permitted crops with structured state records on the same queries.
- [StreamEmbed, Appendix, speedup and redundancy](https://arxiv.org/pdf/2611.18516#page=17) reused or skipped repeated blocks. Across three histories, computation fell to 29–43% of full-frame work. Those GPU measurements do not predict local power use. Compare full frames with changed regions during idle time, scrolling, video and single-character edits. Require every labeled edit to remain retrievable.

## Resolve time and conflicting evidence

- [LongMemEval, §5.4](https://arxiv.org/pdf/2410.10813#page=9) indexed event dates and inferred query intervals. The authors report average recall gains of 11.3% for conversation rounds and 6.8% for sessions. Results depended on time inference. Keep capture time separate from dates printed on screen. Test “seen yesterday” against “due yesterday.”
- [LoCoMo, Table 3](https://arxiv.org/pdf/2402.17753#page=7) reported 90.7 overall recall at ten retrieved summaries but only 31.5 overall answer F1. This dialogue result motivates separate checks for evidence retrieval and answer quality. Ask for the value before an edit, the latest value and a value never shown. Require an explicit unknown answer for the last case.

Replay two sessions across midnight with the same window title and different document versions. Include a brief return to the first version. Hold out entire sessions for evaluation. Report the fraction of queries with the correct interval in the first five results, exact answer accuracy, stale answers and unsupported answers. Record p95 query latency, indexing lag, peak memory, energy and bytes stored per active hour on each target device. Keep visual indexing only if it improves visual answers without breaking the privacy or edit checks.
