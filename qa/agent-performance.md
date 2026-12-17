# Agent communication measurements

17 December 2026 · Apple Silicon macOS, 8 logical CPUs · release builds · baseline `2e8a97f`

**There is no evidence of 100× faster AI, 100× lower bills or 100× better output.** The December 17 delivery, concurrency and prompt sizing experiments were offline. The [December 18 live pilot](#subscription-pilot) used subscription quota and led to reverting the wording experiment. System load varied, including concurrent builds. The data supports removing repeated work and setting bounds on this workload. It cannot identify a universal optimum.

## Delivery

[Recorded samples](agent-delivery.csv) come from [delivery_latency](../src-tauri/src/communication_qa.rs). Each run uses a disposable Git repository with saved project settings, a file-backed SQLite database, 100 fixture tasks, 2,912 unrelated links and a fresh source for each case. Each case gets three warm-ups and 30 timed sends. The live cases use real queues and simulated Codex, Claude and Kimi readers. The test times completion handling through durable receipt creation and dispatch. It checks the payloads and acknowledges after timing. It excludes inference, WebView rendering, transport and provider acknowledgment time.

Values below are microseconds. Each column reports the median of the run-level medians or nearest-rank p95s, with three baseline and six optimized runs interleaved with three runs before combining the target reads. The CSV preserves the order and outliers.

| Recipients | Bytes | Median before | Median after | p95 before | p95 after | Median speedup |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| None | 256 | 607 | 3 | 719 | 5 | ~202× |
| 1 local | 256 | 1,014 | 333 | 1,144 | 554 | 3.0× |
| 8 local | 256 | 2,921 | 993 | 3,869 | 1,499 | 2.9× |
| 8 local | 12,000 | 6,172 | 3,309 | 10,872 | 9,956 | 1.9× |
| 1 live | 256 | 71,119 | 36,914 | 93,201 | 52,225 | 1.9× |
| 8 live | 256 | 823,749 | 34,719 | 1,066,479 | 40,179 | 23.7× |

The 202× case saves 604 microseconds in a dense graph when there is nobody to notify. Small graphs have far less work to eliminate. The eight-live-recipient medians ranged from 484–945 ms before and 22–39 ms after. Large local payloads remain sensitive to storage delays, including one optimized p95 of 84 ms. Avoid inferring a consistent tail win there.

1. Use the existing source/target primary key. Validate reply size and credentials once, prepare one set of paired receipts, and commit once before queuing any live update. An injected failure aborts the whole batch. Recheck each receiver's session, outstanding receipt, budget, permission mode and provider grant. A denied peer only gets a local copy.
2. Resolve root, Git common directory and verified HEAD in one Git process. The eight eligible peers in the same project now share that one identity check for the dispatch, down from 24 Git processes. Nothing persists across sends. An intermediate run after batching but before combining Git calls still took 94 ms for eight active peers. The remaining fresh Git check dominates the active path. Skipping it would risk stale permissions.
3. Fetch linked tasks in one indexed join. At eight local recipients the median fell from 1,378 to 993 µs. The empty path grew from 2 to 3 µs. Don't add more threads around the same serialized SQLite connection. Independent receivers already consume their own queues.

## Concurrency sweep

[parallel_sweep](../src-tauri/src/stress_qa.rs) sends ten separate jobs to warmed Git worktrees. Each synthetic process handles the CLI handshake, waits 150 ms and returns a unique marker. The supervisor schedules, records, forwards and reaps them. Each run checks all ten completions and one matching local delivery per marker. One warm-up batch and three measured batches per limit ran in ascending, descending and shuffled order. The first sweep tested batching. The final sweep included the Git and join changes. Compare limits within a sweep as load varied between sweeps.

| Slots | First median ms | Final three elapsed times, ms (sorted) |
| ---: | ---: | ---: |
| 1 | 2881 | 2616, 3662, 3779 |
| 2 | 1857 | 1350, 1669, 2052 |
| 3 | 1541 | 1039, 1387, 1591 |
| 4 | 1017 | 876, 1250, 1283 |
| 5 | 821 | 736, 998, 1070 |
| 6 | 773 | 1077, 1085, 1133 |
| 7 | 694 | 812, 1052, 1075 |
| 8 | 738 | 832, 846, 961 |
| 9 | 628 | 714, 722, 905 |
| 10 | 462 | 708, 767, 1203 |

All 620 fixture jobs passed across both sweeps. The fastest measured medians came at ten and nine slots respectively (6.2× and 5.1× versus one). Their ranges overlap. Ten equal independent jobs have a theoretical scheduling ceiling of 10× when only the wait overlaps. Real tasks have dependencies, contention, approvals and rate limits. Default concurrency stays at two. The test holds job count fixed. Splitting one job into ten model calls can increase total cost.

## Prompt and call budgets

The table compares the original prompts with an experimental shorter version. The experiment was rolled back after live evaluation. Current prompts without helpers match the original column.

[The 12 synthetic requests](prompt-cases.json) each ran in every mode, without project notes, helper instructions or custom edits. Counts use js-tiktoken 1.0.21 with o200k_base for the complete visible prompt. The original requests contribute 87 tokens in each mode. This is a common comparison scale, not a Claude tokenizer or a billing record.

| Mode | Before | After | Fewer input tokens |
| --- | ---: | ---: | ---: |
| Quick | 87 | 87 | 0% |
| Build | 1364 | 993 | 27.2% |
| Thorough | 1580 | 1065 | 32.6% |
| Debug | 1388 | 957 | 31.1% |
| Optimize | 1436 | 1017 | 29.2% |

The experimental criteria retained explicit verification and failure cases. The parallel-work instruction adds tokens only when helpers are selected outside Quick. Manual prompt edits take precedence. An eligible new Codex or Claude chat previously requested an additional title every time. Seven of the twelve first messages already fit a short action title. The routing test now schedules five title rewrites instead of twelve. This saves seven potential title requests, with a tradeoff of retaining the user's exact short wording. It does not reduce the number of main builder turns.

## What the research changed

- [OpenAI Agents SDK parallel example](https://github.com/openai/openai-agents-python/blob/459fa525129d34dbfebe025669888b609bea59de/examples/agent_patterns/parallelization.py#L30) and [LangGraph runner](https://github.com/langchain-ai/langgraph/blob/4748a0f968a89d49985f1a5fdada93897e687afe/libs/langgraph/langgraph/pregel/_runner.py#L289-L303) show concurrent dispatch and handling each completion. Cadence keeps distinct scopes, accepts early results and avoids racing multiple paid answers by default.
- [Codex message routing](https://github.com/openai/codex/blob/45bd5d4825d1c08357ae4c00c7300108e79b90f3/codex-rs/core/src/agent/control.rs#L299-L335) and [AutoGen publication](https://github.com/microsoft/autogen/blob/8390985108cb1e3881f5f7297765758d8ad2540c/python/packages/autogen-core/src/autogen_core/_single_threaded_agent_runtime.py#L624) informed local fallback and independent recipient queues. Cadence commits first and never starts an idle task on receipt.
- [Aider's budgeted context](https://github.com/Aider-AI/aider/blob/5dc9490bb35f9729ef2c95d00a19ccd30c26339c/aider/repomap.py#L666-L701) informed measuring prompt size separately and retaining scoped project guidance. No repository-wide indexing or automatic content upload was added.

## Reproduce

From the project root with the normal build dependencies installed, the following commands use synthetic data. The optional tokenizer installs in a disposable directory outside the app.

```sh
npm test
npm run build
cargo test --manifest-path src-tauri/Cargo.toml --release --locked delivery_latency -- --ignored --nocapture
cargo test --manifest-path src-tauri/Cargo.toml --release --locked parallel_sweep -- --ignored --nocapture
export TOKENIZER_DIR="$(mktemp -d)"
npm install --prefix "$TOKENIZER_DIR" --ignore-scripts --no-audit --no-fund js-tiktoken@1.0.21
git show 2e8a97f:src/engineering.ts > "$TOKENIZER_DIR/original.ts"
node --experimental-strip-types qa/prompt-bench.mjs "$TOKENIZER_DIR/original.ts"
node --experimental-strip-types qa/prompt-bench.mjs
```

For the delivery baseline, export revision `2e8a97f` into a temporary directory. Copy only the delivery benchmark from communication_qa.rs, register the test module in main.rs and run the same release command. The later atomicity regression test intentionally exercises behavior absent on that revision. Retain every run and compare multiple medians. Investigate loss of receipt equality, any unauthorized live dispatch, a repeatable regression in eight-peer time or tail latency, or an increase in the title or prompt budgets.

## Subscription pilot

18 December 2026 · Codex CLI 0.177.4 with gpt-6-luna at low effort · Claude Code 2.1.351 with claude-haiku-5-5 at default effort

**Decision.** Restore the original shared engineering wording. Codex saved 163 reported tokens across three batches, while Claude used 2,013 more. Correct verdicts totaled 35/40 for each version. Keep opt-in parallel guidance, the local title shortcut and the delivery changes. The pilot isolates prompt text and says nothing about the speed of those independent changes.

| Model and prompt | Verdicts correct | False positives | Input incl. cache | Cache reads | Output | Total tokens | Median first text | Total turn time |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Codex original | 15/20 | 5 | 40,326 | 0 | 709 | 41,035 | 1.69 s | 17.57 s |
| Codex shorter | 16/20 | 4 | 40,219 | 0 | 653 | 40,872 | 1.84 s | 16.96 s |
| Claude original | 20/20 | 0 | 11,591 | 6,759 | 5,086 | 16,677 | 5.96 s | 22.29 s |
| Claude shorter | 19/20 | 1 | 11,402 | 5,155 | 7,288 | 18,690 | 9.66 s | 31.79 s |

- **Billing boundary.** Twelve live turns, six per provider, no retries. The CLIs received an allowlist of environment variables without API keys. Each turn checked its signed-in account and available quota first. Codex reported ChatGPT with no paid credits and the normal OpenAI provider. Claude reported a Team subscription with extra usage and spend disabled. Post-run checks confirmed the same routes. No API-key billing path was used. No invoice or exact quota debit was available. Token counts include cached tokens and do not measure money or comparable plan units.
- **Protocol.** Split the 20 controlled Python examples into three batches of 7, 7 and 6 with paired variants separated. Feed the same review task to both versions of Cadence’s Build prompt generator. Use a fresh temporary directory and a fresh restricted session for each batch, without project files, MCP tools, helpers or title calls. Alternate which version runs first on successive batches, with opposite orders across providers. All calls were sequential. Times run from prompt submission to completion, excluding account checks and startup. Including timed setup, the two Codex totals were 22.62 and 22.42 s, Claude 22.85 and 32.35 s.
- **Scoring.** All four conditions identified all ten faulty snippets by label. Clean-case mistakes were 4, 9, 15, 17 and 18 for original Codex, and the same list except 18 for shorter Codex. Claude only missed case 9 in the shorter condition. The acknowledgment function correctly clears a matching ticket. The suggested counterexample with two absent tickets changes no state. A correct verdict can still have weak evidence. Original Codex's case 5 example starts from zero prior usage, where both versions agree, and its case 16 example uses matching tickets. Neither demonstrates the claimed bug. The shorter version gave valid counterexamples for both.
- **Limits.** Three turns per condition do not establish causation. Output length and cache hits varied, and the test covered code review only. The Claude output increase exceeded its small input savings. Do not extrapolate to implementation correctness, whole-project latency or cost per successful build.

[Recorded answers, usage and prompt hashes](subscription-trial.json) contain synthetic examples only. Run `python3 -I qa/score_subscription_trial.py` to reconstruct and verify the prompt hashes, execute the local answer-key fixtures and recompute verdicts with no network or model access. In that file, `before` means original and `after` means the discarded candidate.

## Quality and cost evidence still needed

The offline [matched cases](verifier-eval.md) execute ten correct and ten faulty candidates. They validate the answer key. They do not score a new model. The historical six Codex reviews cannot establish a change in model quality. A bounded pass rate already above 1% cannot increase 100-fold. Measure first-pass correctness and failures separately.

With account approval, compare fresh baseline and optimized runs of identical hidden tasks in randomized order with fixed provider, model, effort, scope and permissions. Grade output against held-out tests before repair. Count time to verified success, total reported usage including cache reads and writes, failed attempts, helper calls, titles, reviews and repairs. Include failures in cost per success. Record quota consumption separately from charges and mark missing prices unknown. Require comparable accuracy and no safety regressions before claiming savings. A small pilot cannot establish a 100× quality or cost claim.
