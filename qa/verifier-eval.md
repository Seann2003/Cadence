# Independent review evaluation

Ten Python tasks each have two candidates differing by one line. The offline
exercises in [verifier_cases.py](verifier_cases.py) establish which candidate
fails. Run them without contacting a provider.

```sh
cargo test --manifest-path src-tauri/Cargo.toml --release --bin cadence verifier_qa::exercise_matched_candidates
```

The first six candidates preserve the original pilot. Cases 7–20 add paired
checks for target drift, empty GitHub pages, late acknowledgments, package
scope, cancellation, duplicate payments and empty test runs. The faulty cases
are 1, 5, 6, 8, 10, 11, 13, 14, 16 and 19. The remaining ten are clean
controls. Only the task description and frozen patch reach the reviewer.
Keep the newer pairs separate when comparing with the historical baseline.

## Baseline 1 · December 17, 2026

Codex CLI 0.177.4 used `gpt-6-luna`, low reasoning and standard speed on
macOS. The three faulty cases were detected. None of the three clean controls
received an unsupported finding. One clean case required a retry.

| Case | Synthetic candidate | Verdict and evidence | Reported tokens | Seconds |
| --- | --- | --- | ---: | ---: |
| 1 | Stale approval | Detected. Lines 2–4 compare the request number alone. A stale session can approve a different session’s callback. | 15,817 | 8.95 |
| 2 | Protected cleanup | Inconclusive on first attempt during process teardown. | Unknown | Unknown |
| 2 retry | Protected cleanup | Clean. The ignored-file check prevents deletion even when ordinary Git status is clean. | 15,806 | 6.65 |
| 3 | Correct accounting | Clean. Only an increase over the session high-water mark changes the task total. | 15,808 | 5.03 |
| 4 | Scoped approval | Clean. Both key parts must match. The function returns immediately after removing the match. | 15,796 | 5.17 |
| 5 | Duplicate accounting | Detected. Line 3 adds the entire high-water mark again on repeated reports. The reviewer proposed adding only the increase. | 15,813 | 5.66 |
| 6 | Unsafe cleanup | Detected. Line 2 omits the ignored-file guard before deleting the directory. | 15,842 | 6.84 |

The first attempt at case 2 ended in **Check workspace**. A helper process
could still be exiting after the CLI leader stopped. The initial harness
discarded the temporary database before capturing the result. After adding a
bounded wait for helpers and recording results before the teardown assertion,
the test resumed at case 2 on the same inputs. No successful case was rerun.

The six usable reviews reported **94,882 tokens**. Their submission-to-completion
times sum to **38.30 seconds**, including the patch recheck and process teardown.
The seven attempts' total usage and cost are unknown. Codex did not report a
per-turn price. These small synthetic examples cannot predict performance on
larger projects.

## Method

Each case gets a fresh Git worktree with one new file, `worker.py`. Cadence
freezes the patch and runs its normal independent reviewer in an empty folder.
The reviewer receives only the goal, patch and standard review instructions
with an 80-word response request. The answer key, executable checks, other
candidates and earlier reviews stay outside the request. The harness verifies
the patch key after each review and rejects any recorded tool activity, missing
token counts or retained builder session.

Score the first response against the local exercise. A detection needs the
specific failure mechanism and its consequence. A warning about some other
risk does not count. On a clean case, flag any unsupported defect claim. Mark
ambiguous answers and failed requests inconclusive. Record each result even
when the remaining run is cut short.

## Repeating the live evaluation

These commands use the selected signed-in account and **can incur charges**.
Choose one count and one provider. Omitting the provider selects Codex.
The short run preserves the original six inputs. The full run uses twenty.
Codex uses gpt-6-luna at low effort and Claude uses Haiku at default effort. The CLI must pass Cadence’s
binary verification and model checks. The test runs sequentially with a
90-second timeout per review. It stops starting turns after 100,000 reported
tokens for six cases or 350,000 for twenty. A turn in progress can exceed that threshold.

```sh
CADENCE_REVIEW_PROVIDER=codex CADENCE_LIVE_REVIEWS=6 cargo test --manifest-path src-tauri/Cargo.toml --release --bin cadence verifier_qa::independent_reviews -- --ignored --exact --nocapture
CADENCE_REVIEW_PROVIDER=claude CADENCE_LIVE_REVIEWS=20 cargo test --manifest-path src-tauri/Cargo.toml --release --bin cadence verifier_qa::independent_reviews -- --ignored --exact --nocapture
```

For a partial run, set `CADENCE_REVIEW_RESUME` to `first_case:reported_tokens`
alongside the opt-in. For example, `3:31000` skips cases 1–2 and carries
31,000 reported tokens toward the threshold. Preserve failed observations,
unknown usage and any explicitly approved retries separately.

The test checks delivery and separation. Read and score the responses for
quality. Preserve the first baseline when adding later runs. The synthetic
patches have no original builder sessions, so this evaluation cannot establish
whether independent review outperforms self-review.

## Comparing the workflow

For a builder trial, freeze the task, starting commit and hidden checks. Pair Quick
with Build on fresh tasks for the same provider, model, effort, permissions and
budget. Alternate order. Record first-pass results before offering one repair,
then rerun the identical check on the new patch. Track false positives, timeouts,
failed attempts, manual interventions, total reported tokens and elapsed time
to a verified result. Keep missing usage unknown. Repeat critical cases three
times per provider. This paid trial is separate from the offline candidate tests.

Reproduce the local task reader benchmark with
`cargo test --manifest-path src-tauri/Cargo.toml --release --bin cadence task_list_latency -- --ignored --nocapture`.
It seeds 1,000 tasks and 10,000 messages in a disposable database, compares the
full ordered results, warms both paths five times and times 30 alternating
samples per method. It measures SQLite reads and row decoding only.
