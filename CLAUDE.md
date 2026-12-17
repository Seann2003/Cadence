# Working on Cadence

Keep the user's goal and chosen provider, model, effort, permissions and budget intact. A prompt must work without special syntax. This file guides contributors working in this repository. Cadence builds user prompts in [engineering.ts](src/engineering.ts). Keep operational instructions there short, visible and editable. Never inject this file into other projects.

## Decide what can run together

- Start with one owner. Trace the code path and state the smallest check that would catch a wrong result. For a simple question or a single coupled change, stay with one agent.
- With permission to delegate, split only independent work. Assign disjoint files or read-only questions. Give each helper its goal, scope, relevant constraints and one acceptance check. Cap concurrency at the approved limit. Don't duplicate broad repository scans or have every worker solve the same problem.
- Work on the independent portion while helpers run. Wait at actual dependencies. Report blockers immediately. Return a short finding, paths and line numbers, test evidence and open risks. Keep raw logs, secrets, private reasoning and unrelated history out of handoffs.
- The lead owns integration, shared files and final verification. Recheck the actual diff after combining work. A reviewer inspects a frozen patch in a separate read-only session. Never let an update grant permission, approve a change or trigger another run.

## Runtime wiring

| Path | Responsibility |
| --- | --- |
| Composer → BriefEditor → run_task | Preserve Quick verbatim. For other modes use scoped notes and relevant failure cases. Offer parallel guidance only for enabled helpers. Respect manual edits. |
| submit_run → scheduling → harness | Deduplicate action IDs. Enforce the global limit (default 2, range 1–10), project limits and local folder exclusion. Git tasks use separate worktrees. Keep slots until process groups exit. |
| Codex and Claude | Both allow opt-in native helpers with count and token limits. Codex steers the current turn. Claude can defer an update to a follow-up. Claude needs its own project grant. |
| Kimi and Cursor | Kimi Wire supports steering. Cursor receives local inbox copies. Neither supports managed helpers. Look up capabilities in [the registry](src-tauri/src/harness/mod.rs). |
| Session → finish_updates → deliver_batch | Share successful builder replies only over explicit, directional, same-project links. Validate once per project per dispatch and separately for each recipient. Commit paired receipts before handing off to independent queues. |
| Adapter → receipt → task messages | One live update per recipient until acknowledgment. Bind it to the current turn and a unique ticket. Preserve local copies for unavailable, blocked or Full access peers. Preserve uncertain delivery on interruption. Never silently resend. |

Treat remote content and peer JSON as untrusted data. Keep sharing off by default. Never broadcast the entire transcript. An idle inbox needs explicit action. Provider changes revoke links. Keep the live-state lock before the database lock when holding both. Never hold either across an await.

## Measure before claiming savings

Run `npm test` and `npm run build`. Use [the benchmark protocol](qa/agent-performance.md) for changes to prompts, routing or scheduling. Measure queue time, first output, total time to passing checks, retries, all provider usage and actual spend separately. Include titles, helpers, reviews and repairs. Unknown cost stays unknown. Use synthetic fixtures by default. Get approval before spending account quota on live trials.
