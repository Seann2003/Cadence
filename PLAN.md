# Cadence — Smarter Parallel Agents + Light Recovery (working plan)

**Current macOS build.** Cadence now includes the XY-Zed palette, local IBM Plex Sans and Lilex fonts, project creation and switching, searchable history, global and per-project agent limits, Codex and Claude model selection, account and context warnings, estimated spending limits, provider connection snapshots, guarded recovery, optional patch review with project opt-in for cross-provider review, local squash integration and guarded worktree cleanup. Plain folders run directly without Git initialization. The implementation checklist below retains the original QA scope. Partial delivery does not imply every acceptance case has passed. See the [build notes and current limitations](README.md). Start with the [delivery plan](#delivery-plan), [implementation tasks](#implementation-tasks) and [review report](#gstack-review-report). Earlier alternatives are retained as decision history. The user authorized implementation after selecting Graphite. Earlier reviews describe the planning baseline.

**Desktop selection styling.** Use a background highlight for the selected task or project. Keep the left edge clear of accent stripes, including inset shadows. Keep the keyboard focus outline visible. See the [usage card with sample data](designs/usage.png).

## Origin

The source design was written as a feature plan **for T3 Code** (pingdotgg/t3code):
TeamRun / WorkItem / ScopeReservation / ThreadHealth projections, new orchestrator
events, Builder+Verifier, Best-of-N, soft scopes, heartbeat recovery, cost caps.
Its section 8 maps every piece onto T3 internals (`apps/server/src/orchestration-v2/Orchestrator.ts`,
`EventSink`, `EffectWorker`, `packages/contracts`, `packages/client-runtime`).

User constraint (2026-12-17, chat): "i dont like t3 code cause they have telemetry."
D1 settled the host choice. Cadence is a standalone local tool. On December 17 the user handed this review to Codex. That handoff leaves the product’s provider defaults undecided.

## Source plan summary (unchanged, for reference)

- Phase 0 – Recovery: heartbeats, suspect→dead→reclaim, startup sweep, first-class ForceStop.
- Phase 1 – Builder + Verifier, TeamRun/WorkItem basics, soft scope reservation + conflict warnings, per-run token counter.
- Phase 2 – Best-of-N, Work Items board, concurrency caps.
- Success metrics: % "Working" threads actually alive, time-to-recover, verifier finding acceptance, merge-conflict time, tokens per shipped parallel feature.

## Evidence gathered (premise check)

| Fact | Source | Confidence |
|---|---|---|
| T3 Code telemetry is on by default; opt-out is env var `T3CODE_TELEMETRY_ENABLED=false` or `DO_NOT_TRACK=1`; no in-app toggle; a community toggle PR was closed | mindstudio.ai, pasqualepillitteri.it (secondary blogs) | medium — not verified against upstream docs |
| T3 Code removed analytics that derived IDs from Claude/Codex auth files (late Nov 2026); collection itself continues | magica.com, neoteo.com | medium |
| t3code source is MIT; trademark reserved, forks must rebrand | upstream README via instagit.com | high |
| Crowded OSS field of worktree-per-agent GUIs: Parallel Code (MIT), Emdash, Termic (AGPL), Orca, Pragma, VibeTree, FleetCode, coder/mux, Claude Squad | search results | medium — telemetry posture of each NOT checked |
| None of the surveyed tools advertise an independent Verifier / Best-of-N ranking as a first-class flow | search results | low-medium |

## Decision ledger

| ID and owner | Contract and evidence | Current | Proposed | Status | Exact approval and scope |
|---|---|---|---|---|---|
| D1-HOST (user) | Plan is coupled to T3 internals; user rejects T3 for telemetry; cadence/ is empty | Build inside T3 Code | A) Greenfield thin Cadence: CLI/daemon over Claude Code + Codex CLIs, git worktrees, SQLite event log; ship Builder+Verifier first. B) Fork t3code → Cadence, strip telemetry, keep plan architecture. C) No new app: Builder+Verifier as a script/skill on plain Claude Code worktrees; adopt a telemetry-free OSS GUI only if needed | approved: A | D1 answer 2026-12-17 (AskUserQuestion): "Greenfield thin Cadence (recommended)". Scope: Cadence is a new, self-owned, telemetry-free local tool; the source plan's T3 mapping (§8) and T3-specific recovery are dropped as written; features are re-planned on the new host. Does not approve any feature list yet. |

## Answered decision (D1-HOST) — A) Greenfield thin Cadence

Commitment comparison:

| Commitment | Source/approval | Current | B Fork | A Greenfield thin | C No app |
|---|---|---|---|---|---|
| Excludes host analytics by design | user constraint | no (opt-out env) | yes (you delete it) | yes | yes (Claude Code's own telemetry still applies — separate decision) |
| Reuses T3 event-sourced orchestrator, UI, mobile | source plan §8 | yes | yes | no | no |
| Phase 0 recovery work needed | source plan §4 | yes | yes | requires child reconciliation after restart | no |
| Builder + Verifier | source plan §3A | yes | yes | yes, first milestone | yes, as a command |
| Best-of-N, Work Items board, scopes | source plan §3B–D | yes | yes | later phases | no |
| Ongoing upstream-merge burden | — | none | high (fast-moving Effect codebase, rebrand required) | none | none |
| Time to first useful Verifier run | — | n/a | ~1–2 wks (learn codebase + strip telemetry) | ~3–5 days | ~1 day |

Question: D1 — D1-HOST: T3 Code is out because of its telemetry, so where should this parallel-agents plan live?
Header: Host
A) Greenfield thin Cadence (recommended)
Effort M, risk medium. A small local daemon/CLI you own: spawns Claude Code/Codex CLIs in git worktrees, logs events to SQLite, ships Builder+Verifier first, Best-of-N next. ✅ No Cadence analytics and no fork to keep rebasing against a fast-moving upstream. ✅ The plan's best idea (independent Verifier) lands in days, not after a recovery phase. ❌ Gives up T3's existing UI, mobile app and orchestrator, so any GUI is new work later.
B) Fork t3code, strip telemetry
Effort L, risk high. MIT fork renamed Cadence; delete analytics, then implement the plan as written. ✅ Keeps the plan's architecture, UI and mobile clients nearly intact. ✅ Phase 0 recovery fixes real stuck-"Working" pain you already see. ❌ You inherit a large Effect-based codebase and must re-strip telemetry on every upstream merge, or freeze and diverge.
C) No new app: script + existing tools
Effort S, risk low. Builder+Verifier as a command/skill over plain Claude Code worktrees; adopt a telemetry-free OSS worktree GUI only if needed. ✅ Smallest build; you can try the Verifier pattern tomorrow. ✅ Tests whether you even need an app before writing one. ❌ No board, health tracking or Best-of-N ranking; you stay dependent on someone else's GUI.

## Step 0 — Premise, leverage, dream state (SCOPE EXPANSION; D1-HOST = A)

Mode provenance: user chose "Scope expansion (recommended)" via AskUserQuestion, 2026-12-17.

### 0A. Premise
- Real problem: running several coding agents at once produces (1) work nobody independently checked, (2) collisions between agents editing the same files, (3) zombie or "stuck" sessions, (4) costs nobody can see, and now (5) a host app that tracks you.
- A live parent can observe child exits. After a crash, reconcile process identity before stopping or restarting anything. A silent process may be waiting for authorization. Preserve unfinished work when ownership is uncertain.
- Do-nothing cost: keep using T3 with `DO_NOT_TRACK=1` (trust their env-var honouring), and keep self-reviewing agent output.
- Cadence controls its own analytics and child startup settings. Socket observations can miss connections and cannot distinguish telemetry from inference on the same encrypted endpoint. Proving a stronger guarantee remains open.

### 0B. Existing leverage (greenfield: what we reuse instead of build)
| Sub-problem | Reuse |
|---|---|
| Isolation | Git projects use one branch and worktree per task. Plain folders use direct local tasks (D13) |
| Agent execution | Codex app-server over standard input/output per active run (engineering D4 A). Check Claude repository trust before launch (engineering D5 A). |
| Session resume | Claude session ID or Codex app-server thread ID after confirmed exit. A saved ID alone cannot restore a lost live connection. |
| Event log + projections | Local SQLite in WAL mode. Keep conversation content in deletable records outside the append-only lifecycle log (D18). |
| Diff / verification input | Freeze a candidate snapshot including intended new files and uncommitted changes. Review and test the same snapshot against the pinned base. |
| Test gate | project's own test command |
Rebuild nothing T3-specific; the source plan's event/command vocabulary (TeamRun, WorkItem, Scope, ForceStop) carries over as names only.

### 0C. Dream state
```
  CURRENT STATE                   THIS PLAN (MVP)                     12-MONTH IDEAL
  T3 Code w/ telemetry;   --->    Desktop chat, one agent          --->  Local-first agent foreman: decompose
  agents self-review;             solo worktree + optional               goal -> lanes; N candidates per lane;
  stuck "Working" threads         verifier; SQLite event log;           cross-model verification; test-gated
                                  no host analytics        merge; budget caps; verifiable privacy
```

### 0G. Expansion analysis
- 10x check: the 2x-effort version is "every change any agent makes gets an independent, different-model review plus a test gate before you ever look at it." That turns parallel agents from "more diffs to babysit" into "fewer, pre-vetted diffs."
- Platonic ideal (user experience first): you type one goal; Cadence quietly proposes 3 lanes, runs them, each verified by a different model, and pings you with one screen: "2 ready to merge (tests green, verifier clean), 1 needs you: verifier found X." You never see a stuck spinner, and `cadence privacy` shows applied controls, observed destinations and gaps in coverage.
- Delight scan (≤30-min-ish adjacencies): verifier findings as a checklist you tick; `cadence resume` after a laptop sleep; per-run token/$ line in the summary; `cadence clean` to prune finished worktrees; desktop notification when a run needs you.

### Expansion decisions
| Row | Proposal | Effort | Status |
|---|---|---|---|
| X1-PRIVACY | Verifiable no-telemetry child environment + egress check | S | approved: ADD (D3 answer 2026-12-17, "Add to scope (recommended)"). Scope: children launched with known telemetry opt-outs; `cadence privacy` shows env applied + observed outbound hosts; Codex controls documented below; drift test required. |
| X2-XMODEL | Cross-model verifier (Codex checks Claude's work, and vice versa) | S | Approved D4, 2026-12-17, user chose A. Default to a fresh session with the same provider. Cross-provider review requires explicit project opt-in before sharing code. Show the receiving provider and possible separate charges before consent. |
| X3-BESTN | Best-of-N with test-gated ranking | M | Deferred D5, 2026-12-17, user chose B. Outside current scope until single-candidate verification and spend controls are proven. See [backlog](TODOS.md#best-of-n). |
| X4-RESUME | Crash recovery and session resume | S | Approved D6, 2026-12-17, user chose A. Preserve worktrees, reconnect where supported and offer explicit resume. No automatic retries. |
| X5-BUDGET | Usage, spending thresholds and concurrency limits | S | Approved D7, user selected A. Show reported tokens as they arrive. Separate subscription usage from API cost estimates and show unknown when pricing is unavailable. Enforce configurable concurrency limits and pause new work at the run’s spending threshold. In-flight requests can overshoot. |
| X6-UI | Desktop app | L | Approved D9, user chose A as the long-term product direction. See desktop workflow below. |

### D8 — Solo by default (approved A)

Sending a task starts one agent without a mode picker. Additional agents require explicit user action. Request independent review at launch or on the finished diff without rerunning the builder. D4 governs provider choice when review is requested. D7 limits how many agents may run and never triggers additional agents. Privacy, recovery and usage controls apply to solo runs.

### D9 — Desktop workspace (approved A)

Cadence’s primary interface is a local desktop app with conversations, file diffs, terminals and agent management. The local execution layer owns provider processes, Git and recovery. Earlier command examples illustrate behavior and do not require a separate public CLI.

First release after engineering D2 A — open a repository, send a task, inspect its diff and optionally request review. Show usage, stop and recovery actions in the conversation. Open the task worktree in the user's external terminal. Embedded terminal support is deferred.

### D10 — Tauri + React (approved B)

The user chose Tauri to reduce memory use compared with T3 Code. Use React in the system WebView and keep process supervision, Git and SQLite in Tauri’s Rust backend. Start with one shared WebView for conversations. Switching threads must preserve running work without keeping every transcript mounted.

Keep history on disk, page older messages on demand and render only visible portions of long conversations and diffs. Bound in-memory output buffers. Release readers, watchers and terminal resources when their work ends. Never discard unsaved work or stop a live agent to meet a memory target.

**Memory release criterion (engineering D7 A)**

- Compare release builds of Cadence and T3 on the same Mac, repository, provider version and workload. Use three runs per app and record median settled memory and peak memory locally.
- Measure idle startup, one active agent, a long conversation with a large diff, and repeated thread switches. After ten start/stop cycles, wait one minute and check for retained memory and orphaned processes.
- Report app and attributable WebView or renderer helpers separately from provider CLIs, terminals and tools. Also report the combined physical footprint. Document shared processes that cannot be attributed reliably.
- Require a lower median combined physical footprint in MiB than T3 at idle and with one active agent, beyond run-to-run variation. Include the app, attributable helpers, provider and tools without counting shared memory twice. If attribution or variability prevents a conclusion, report the comparison as inconclusive. Require no sustained growth across warmed-up cycles and no orphaned children after confirmed stops. Investigate peak regressions. Set absolute budgets after the first baseline. No measurements exist yet.

### D11 — Background agent lifecycle (approved A)

Switching conversations leaves active agents running under Rust supervision. Persist output as it arrives and show a lightweight status for each background run, including requests for approval. When an offscreen run finishes, save its final state and release its live resources. Reopening a completed conversation loads saved history without starting a provider or spending tokens.

Verify by visiting 100 completed conversations while one agent runs. Confirm the same agent continues, output is complete, and memory stabilizes after warm-up. Let it finish in the background, then reopen it and check that the final result appears without a new provider launch.

### D12 — Close to tray while work remains (approved A)

Closing the last window saves drafts and releases the WebView. While work is running, queued or awaiting approval, keep the Rust supervisor alive with a tray action to reopen the workspace. Indicate pending approvals in the tray. Closing a window never grants permission or cancels work.

When the last job settles, persist the result and release resources. Exit automatically only if no window has reopened and no work remains. Closing an idle workspace exits immediately after saving.

Check that closing during an approval wait and reopening from the tray restores the same request once. Test completion with the window closed and with it reopened. Only the closed case should exit, and both should retain the final result.

### D13 — Isolate every task by default (revised A approved)

For a Git project, each new task gets its own branch and Git worktree, regardless of agent count or concurrency. Opening or creating a plain folder never initializes Git. Show direct local access before launch and serialize overlapping local tasks. Show the base commit and make clear that uncommitted changes in the original checkout stay there. Only explicit Local mode allows direct edits in that checkout. If isolation fails, stop before launching a writer and explain the failure. Never silently switch to Local mode.

Follow-ups and resumes reuse the task workspace. An optional verifier reads the frozen candidate without becoming a second writer. D7 controls how many agents execute at once, independently of workspace allocation.

Acceptance check — start ten tasks against the same commit with a two-agent limit and uncommitted changes in the original checkout. Verify ten distinct branches and worktrees, at most two active agents, independent edits to the same path and unchanged original files, index and checked-out branch. Resume one task and confirm it retains its edits.

### D14 — Review and apply (approved A)

Preview the result of integrating the frozen candidate into the selected local target branch without modifying the target. Show the resulting diff and any conflicts. One explicit Apply action integrates the reviewed result. Publishing or opening a PR requires a separate user action.

Serialize applications per target. Recheck the candidate, target commit and checkout state before applying. If either revision changed, refresh the preview and require a new review. Block conflicts and dirty target checkouts without stashing, resetting or dropping work. Keep the task available for resolution.

Acceptance check — preview two tasks editing the same line. Apply the first and confirm the second preview becomes stale. Refresh and show the conflict without altering either task or the target. Verify a clean non-conflicting apply produces exactly the reviewed tree.

### D15 — Smart worktree cleanup (approved A)

After confirmed integration, automatically remove only the Cadence-created task worktree. Retain the task branch, commits and conversation so a follow-up can recreate the workspace. Exclude Local mode and user-managed checkouts.

Serialize cleanup with task starts and resumes. Immediately before removal, verify ownership, the exact integrated task revision and that no agent or terminal is using the workspace. Skip removal if there are staged, unstaged, untracked or ignored files, including local secrets and build output. On uncertainty or failure, keep the worktree and show why. Use Git’s non-forced worktree removal.

Acceptance check — remove a clean integrated worktree and reopen it from the retained branch. Confirm that a newer commit, an ignored file, an untracked file, pending edits, an active session or an unmerged task each prevents removal.

### D16 — Project-defined setup (approved A)

Configure an optional setup command once per project. Show the command, working directory and requested environment access before granting project-local approval. Explain that invoked scripts can change between revisions. Repository content cannot grant approval. Require fresh approval for a changed command or expanded environment access. Never copy local environment files by default.

Run approved setup in each newly created task worktree before launching its agent. Skip setup when resuming an existing workspace or using Local mode. On failure, preserve the workspace, show the error and offer explicit retry without starting the agent.

Acceptance check — create two worktrees and resume one. Expect two setup runs. Verify that a changed command waits for approval, an unselected environment file stays absent and a failed setup prevents agent launch.

### D17 — Project permissions and task overrides (approved A)

New projects start supervised. Store the user's project default locally, outside the repository. Show effective permissions before launch and allow an explicit override for one task without changing the project default. Neither repository content nor agent output can grant additional access.

Check permissions on launch and resume. If the provider cannot enforce the selected restrictions, block launch and explain the limitation. A worktree separates file changes but provides no security sandbox. Agent permissions do not grant setup approval (D16), cross-provider consent (D4) or permission to apply changes (D14). For Claude, confirm trust once per verified local repository and its Cadence-created worktrees. Recheck identity and revocation on launch and resume (engineering D5 A).

Acceptance check — grant one task more autonomy, then start another in the same project. Verify the second remains supervised, a repository setting cannot elevate it, and an unsupported permission mode never silently falls back to broader access.

### D18 — Local-only conversation history (approved A)

Store searchable conversations in local SQLite with no Cadence cloud sync. Rely on OS storage protection for the MVP. Exclude credential fields and raw environment dumps from logs and redact recognized secrets before persistence or indexing.

Manual deletion removes Cadence’s transcript, search entries and cached copies without deleting Git work. Keep transcript content out of lifecycle events so replay cannot restore deleted messages. Explain that deletion does not erase provider histories, backups or guarantee forensic erasure. Model requests still send context to the authorized provider.

Acceptance check — search for a saved conversation after restart, delete it, restart and rebuild the index. Verify the conversation remains absent, unrelated history and Git work survive, and a test credential never appears in logs or search.

### D3 privacy checks for Codex

The [Codex configuration reference](https://developers.openai.com/codex/config-reference/) states that `analytics.enabled=false` disables built-in Statsig metrics. Explicit OTLP exports remain independent. Set `otel.exporter`, `otel.trace_exporter` and `otel.metrics_exporter` to `"none"` as well. Pass overrides per child and leave user settings intact.

Codex CLI 0.177.4 accepted these options with `features list`. Runtime traffic remains untested. Test with an enabled exporter pointing at a local collector, verify that the collector works before applying overrides, and repeat after CLI upgrades. Report any enforced settings or missing observation coverage. Keep provider access to source code a separate, explicit project choice.

Engineering D6 A applies to Claude and Codex. Before starting or resuming a run, check the installed provider version against its privacy test result. Block the updated version while verification is missing, pending or failed. Run checks without project content. A configuration parsing check alone cannot release the block. Show the reason and leave verified providers available under their existing permission rules. Never switch providers automatically.

### D6 recovery behavior

On startup, check unfinished runs against the recorded process identity and provider session. Preserve the worktree in every case.

- Confirmed alive — reconnect where supported. Otherwise show that the process is running but detached and prevent a duplicate launch.
- Confirmed stopped — mark interrupted. Offer one-action resume with the saved session when supported. Explain unavailable or expired sessions and leave the work accessible.
- Uncertain ownership — show unknown status. Never kill or relaunch on PID alone.

Resume requires user action. Serialize resume requests per run and recheck ownership before launch. Test a surviving child, a reboot, PID reuse, an expired session and simultaneous resume requests.

## Engineering review of Cadence (PLAN.md)

### Scope record

- Feature answers: Engineering D1 B uses the existing plan. Engineering D2 A defers the embedded terminal. For v1, open the existing terminal in the task worktree and keep agent output, command approvals and execution logs in Cadence.
- Structure: Engineering D3 B, smaller arrangement. One Tauri Rust runtime using Tokio, four primary modules, no separate Cadence daemon. The 30–40 source and configuration files are an estimate excluding generated files and tests.
- Accepted scope: Preserve product decisions D1–D18, including D5's Best-of-N deferral, revised D13 isolation and all safety, performance and verification requirements. Only the embedded terminal moves out of v1. No change to agent management.
- At scope selection, R1–R4 were pending. Their final dispositions are in the approval audit.

```text
React workspace + tray actions
            |
            v
Tauri Rust runtime
  Tasks       scheduling, permissions, budgets, recovery and task state
  Providers   Codex and Claude child processes and protocol handling
  Workspaces  Git worktrees, diff, integration and cleanup
  Storage     local SQLite access
```

### Scope challenge

Scope reduced per recommendation (engineering D2 A). The choice of four modules in D3 B preserves all other requirements. The workspace has no Git history, application, CI or packaging configuration. Local probes used Git 2.47.1, SQLite 3.51.0 with FTS5, Codex 0.177.4 and Claude Code 2.1.346 on macOS arm64. These are interface checks only. Packaging targets and release channels remain unspecified.

| Premise | Plan evidence | Verdict |
|---|---|---|
| A pending approval survives closing and reopening the WebView | PLAN.md:142 | Unverified |
| A surviving provider can reconnect after a Rust crash | PLAN.md:202 | Unverified |
| Provider privacy settings suppress actual telemetry | PLAN.md:196 | Unverified |
| Cadence consumes less memory than T3 | PLAN.md:128 | Unverified |

The scope checklist covered 15 applicable rows, with four unverified premises. No application tests or benchmarks have run.

1. [CRITICAL] (confidence: 8/10) PLAN.md:76,142. Codex review. The proposal names `codex exec --json` but also requires “reopening from the tray restores the same request once.” The installed exec help documents event output. It does not establish a reply channel. The local app-server schema defines explicit permission requests and replies. R1a below covers the Codex connection model.
2. [CRITICAL] (confidence: 8/10) PLAN.md:76,178. Codex review. The original proposal used `claude -p --output-format stream-json` and requires “New projects start supervised.” Installed Claude help warns “The workspace trust dialog is skipped when Claude is run in non-interactive mode”. The host must establish project trust and verify restrictions before launch. See R1b.

### Engineering decision ledger

#### R1a. Codex approval channel ownership

Finding 1, CRITICAL, confidence 8/10, PLAN.md:76,142,180, Codex review. Must ship for supervised Codex.

Plan baseline: Product D12 A keeps approvals reachable with the WebView closed. D17 A blocks unsupported permissions. Engineering D3 B gives Rust responsibility for processes. The example command on line 76 does not specify approval routing.

Runtime evidence: `codex exec --help` describes JSON output. `codex app-server --help` supports standard input/output. The local 0.177.4 schema from `codex app-server generate-json-schema` lists `item/commandExecution/requestApproval`, `item/fileChange/requestApproval`, `item/permissions/requestApproval` and `serverRequest/resolved`. No live approvals, fault tests or memory measurements yet.

| Commitment | Current | A | B |
|---|---|---|---|
| Supervised Codex channel | Output example only | Dedicated app-server child per active run over standard input/output | One app-server child per project over standard input/output with separate threads |
| Approval routing | D12, D17 | Rust binds request to live connection, run and thread, rejects stale or duplicate replies | Same checks, shared connection routes by thread |
| Process lifetime | D11, D12 | Release when run ends | Release when last project run ends |
| Required proof | D12, D13, D17 | Concurrent prompts, tray reopen, child exit, no permission widening | Same checks including multiple threads on one connection |
| Other decisions | D1–D18 and engineering D2–D3 | Unchanged. R1b, R2–R4 pending | Unchanged. R1b, R2–R4 pending |

Question D4:
Engineering D4 — How should Cadence handle simultaneous Codex approvals?
Cadence, local plan, PLAN.md:76,142. Two tasks can ask to edit different files while the window is closed. Rust needs a reliable way to send each decision back to the correct task. A routing mistake could authorize the wrong change.
Recommendation: A because a dedicated connection makes it easier to contain a provider failure and verify which run owns a request.
Note: options differ in kind, not coverage — no completeness score.
Net: A isolates provider failures. B may reduce memory use during simultaneous runs.

Header: Codex approval connections

Options:

A) Per active run (recommended)

Start a dedicated Codex app-server child over standard input/output for each active run and release it when the run ends. This simplifies routing and limits a child crash to one run. Concurrent children may consume more memory. Estimated engineering effort for routing and checks, human 2–3 days / CC 4–6 hours.

B) Per project

Share one Codex app-server child over standard input/output across active project threads and release it when the last run ends. This may reduce duplicated memory and process startup. More routing logic needs maintenance, and losing the child interrupts every active Codex task in that project. Estimated engineering effort for routing and checks, human 3–5 days / CC 6–10 hours.

State: approved
Actual answer: Engineering D4 A, “Per active run”.
Accepted scope: Providers starts a dedicated Codex app-server child with its own standard input/output connection for each active Codex run and releases it when the run ends. Queued tasks and completed history need no process. Rust binds approval requests to the live connection, run, thread and request ID. Reject stale or duplicate answers. Verify concurrent prompts, closing and reopening the tray workspace, child exit and no permission widening. R1b and R2–R4 remain open. No claim of measured savings.
History: Previously pending and unanswered. The initial output-only command example on line 76 was `codex exec --json`.

#### R1b. Claude workspace trust

Finding 2, CRITICAL, confidence 8/10, PLAN.md:178–180,242, Codex review. Must resolve before launching Claude on project content.

Plan baseline: D13 creates separate task worktrees. D17 requires supervision and forbids repository-driven permission changes. D16 setup approval is separate. The original launch example was `claude -p --output-format stream-json`. The lifetime of explicit workspace trust was unspecified.

Runtime evidence: Claude Code 2.1.346, `claude --help` for `--print`, `--permission-prompts` and `--safe-mode`. Piped execution skips the workspace trust dialog. Host permission prompts concern subsequent operations. Safe mode disables ordinary customizations but managed settings and managed plugin hooks can still apply. No live provider request or project hook was run. Customization policy is outside this choice.

| Commitment | Current | A | B |
|---|---|---|---|
| Claude workspace consent lifetime | Unspecified | Once per verified local repository, covering its Cadence worktrees | Once per task in that repository, including its resumes |
| Identity change or revocation | D17 local control | Require new consent before launch or resume | Same |
| Effective rights | D4, D14, D16, D17 | No additional provider, apply, setup or tool rights. Block if restrictions cannot be enforced | Same |
| Required proof | D13, D17 | Two tasks, one trust prompt. Denial prevents launch. Test replacement, revocation, resume and attempted elevation | Same with two trust prompts |
| Other decisions | Engineering D4 A | Unchanged. R2–R4 pending | Unchanged. R2–R4 pending |

Question D5:
Engineering D5 — How often should Cadence ask you to trust a project before starting Claude?
Claude skips its trust dialog when Cadence runs it in the background. A new task can check out different code from the same repository. This choice determines whether that task inherits your earlier workspace consent. See PLAN.md:178–180,242.
Recommendation: A because it keeps ten tasks in one trusted project to one trust prompt while retaining separate tool approvals.
Note: options differ in kind, not coverage — no completeness score.
Net: Project trust reduces interruptions. Task trust gives you a fresh checkpoint for unfamiliar branches.

Header: Claude workspace trust

Options:

A) Per project (recommended)

Confirm once for the verified local repository and its Cadence-created worktrees. Ten tasks share one decision, including new branches you may not have inspected. Recheck identity and revocation on launch and resume. Estimated effort including checks, human 1–2 days / CC 2–4 hours.

B) Per task

Confirm once for each Claude task, retaining consent for that task's resumes. This gives unfamiliar branches their own checkpoint but means ten prompts for ten tasks. Recheck identity and revocation on launch and resume. Estimated effort including checks, human 1–2 days / CC 2–4 hours.

State: approved
Actual answer: Engineering D5 A, “Per project”.
Accepted scope: Ask once before Claude first accesses a verified local repository. Its Cadence-created worktrees inherit trust, including branches the user may not have inspected. Store consent outside the repository. Check identity and revocation on launch and resume. Require fresh consent after replacement or revocation and block launch on denial. This grants no additional provider, tool, setup or integration rights. Test two tasks with one prompt, refusal, replacement, revocation, resume and attempted elevation. R2–R4 remain separate.
History: Previously pending and unanswered. No automatic workspace consent was established by D17.

#### R2. Recovery after losing the live connection

3. [CRITICAL] (confidence: 8/10) PLAN.md:202–206, Codex review. “Confirmed alive — reconnect where supported. Otherwise show that the process is running but detached and prevent a duplicate launch.” A saved session ID can select conversation history. It cannot by itself replace the pipe to a running process.

Plan baseline and disposition: Already covered by product D6 A, D12 A and engineering D4 A. Closing a window leaves Rust and its live connections intact. After a supervisor crash, reconcile process identity before enabling any write or resume. A verified survivor with no working channel is detached. Unknown ownership stays unknown. Neither state permits a second writer. Only offer manual session resume after confirmed exit. Revalidate trust and permissions. Never replay an approval from the lost connection.

Runtime evidence: Codex 0.177.4 app-server help lists standard input/output and separate socket transports. Engineering D4 selected standard input/output. Claude 2.1.346 help describes resuming a conversation by ID. Neither check demonstrates reattaching to a surviving child. Test window closure separately from supervisor death during an approval. Verify one live request in the first case and no duplicate process or stale response in the second. Runtime proof pending.

#### R3. Untested provider updates

4. [CRITICAL] (confidence: 8/10) PLAN.md:100,196, Codex review. “Test with an enabled exporter pointing at a local collector, verify that the collector works before applying overrides, and repeat after CLI upgrades.” The plan leaves launch behavior during the gap between an update and a passing check unspecified.

Plan baseline: Product D3 A requires opt-outs, drift tests and disclosure of observation gaps. Product D17 A blocks unsupported permissions. Neither a failed check nor a missing control qualifies for an exception under this choice.

Runtime evidence: With analytics off and all three OpenTelemetry exporters set to none, Codex 0.177.4 accepted `app-server --strict-config --print-startup-config`. The two returned fields were `appServerVersion` and `configRequirements`. This checks configuration parsing only. No live traffic measurement or equivalent Claude proof was performed.

| Commitment | Current | A | B |
|---|---|---|---|
| New provider version accepting known controls but awaiting a drift test | Unspecified | Block that version until the check passes | Require explicit one-run consent, then ask again if still untested |
| Missing controls, failed checks or unsupported permissions | D3, D17 | Block | Block |
| Opt-outs, local evidence and disclosure of observation limits | D3 | Required | Required even with consent |
| Proof | D3 upgrade checks | Verify untested version stays blocked and passing version is released | Verify no silent launch or persisted exception, then normal launch after passing |
| Remaining scope | R4 pending | Unchanged | Unchanged |

Question D6:
Engineering D6 — What happens after Claude or Codex updates?
Cadence, PLAN.md:196. A new CLI version might accept the same privacy settings but behave differently. Until its privacy check passes, should Cadence allow that version to run?
Recommendation: A because it avoids sending project content through a version awaiting the agreed privacy check.
Note: options differ in kind, not coverage — no completeness score.
Net: A can interrupt work after an update. B lets you accept the uncertainty one run at a time.

Header: Untested provider updates

Options:

A) Wait for verification (recommended)

Block the updated version until its privacy check passes. Other verified providers remain available under existing consent rules. An automatic CLI update could temporarily interrupt work. Estimated policy and test effort, human 1 day / CC 2 hours.

B) Allow once

When controls are accepted but the check has not run, show the uncertainty and allow explicit consent for one run. Never remember that exception. A failed check or missing control still blocks launch. Estimated policy and test effort, human 1–2 days / CC 2–4 hours.

State: approved
Actual answer: Engineering D6 A, “Wait for verification”.
Accepted scope: Block updated Claude and Codex versions until the privacy check passes. No one-run override. Missing controls and failed checks remain blocking. Preserve opt-outs, local evidence, disclosure of observation limits and existing provider consent. Verify that an update invalidates prior clearance, the new version stays blocked while untested or failing, and a passing check restores eligibility only for that version. R4 remains pending.
History: Previously pending and unanswered. Product D3 defined the checks but left this interval unspecified.

#### R4. Memory release criterion

5. [INFORMATIONAL] (confidence: 8/10) PLAN.md:127–128, Codex review. “Also report the combined physical footprint.” “Require lower median idle and solo memory than T3 beyond run-to-run variation”. These proposals leave open which measured total determines release readiness. The app and the whole workload could move in opposite directions.

Plan baseline: Product D10 B prioritizes lower memory. D11 A requires memory to stabilize across repeated switches. Engineering D4 A uses one Codex process per active run. The choice below changes only which footprint must improve.

Runtime evidence: macOS arm64, `footprint -h` documents targeting multiple process IDs, byte output and repeated sampling. No Cadence build exists. Helper attribution, actual memory and variability remain unverified.

| Commitment | Current | A | B |
|---|---|---|---|
| Total that must beat T3 at idle and with one active agent | Unspecified | Combined app, attributable helpers, provider and tools | App and attributable helpers |
| Measurements | D10 proposal | Record both breakdown and combined physical footprint in MiB, avoid double counting shared memory | Same |
| Comparison | PLAN.md:125–128 | Same Mac, release builds, repository, provider version and workload. Compare settled medians beyond observed variation. Report uncertain attribution. | Same |
| Lifecycle | D10–D12 | Check long diffs, repeated switches, retained memory, peaks and orphaned children | Same |
| Structure and privacy | Engineering D3–D6 | Unchanged | Unchanged |

Question D7:
Engineering D7 — Which memory result should determine release readiness?
Cadence, PLAN.md:127–128. The desktop app could use less memory than T3 while its agent processes consume the savings. Both options measure the app and the combined workload. Which one has to beat T3?
Recommendation: A because the combined footprint measures the memory your Mac actually needs to do the same work.
Note: options differ in kind, not coverage — no completeness score.
Net: A protects total memory use. B makes the release decision less sensitive to fluctuations in provider memory.

Header: Memory release criterion

Options:

A) Combined footprint (recommended)

Require the combined app, helpers, provider and tools to beat T3 at idle and with one active agent. This catches memory shifted into child processes. Variable provider usage may make the comparison inconclusive and require a rerun.

B) App and helpers

Require the desktop app and its WebView or renderer helpers to beat T3 in the same scenarios. Report agent and tool usage alongside it. This isolates desktop improvements but allows release even if the combined footprint rises.

State: approved
Actual answer: Engineering D7 A, “Combined footprint”.
Accepted scope: The combined app, attributable helpers, provider and tools must beat T3 at idle and with one active agent under equivalent workloads. Keep the component breakdown, document uncertain attribution, avoid double counting and retain all lifecycle checks. A lighter shell alone cannot pass. Measurements remain outstanding.
History: Previously pending and unanswered. D10 required memory efficiency but left the deciding total open.

Scope Challenge result: scope reduced per recommendation (engineering D2 A). Findings 1 and 2 accepted under engineering D4 A and D5 A. Finding 3 covered by product D6 A, D12 A and engineering D4 A. Findings 4 and 5 accepted under engineering D6 A and D7 A. These are design decisions. Runtime evidence remains outstanding.

## 1. Architecture review

### Ownership and data flow

Engineering D3 B assigns scheduling and lifecycle decisions to Tasks. Keep that authority in Rust when the WebView closes. The following is the proposed implementation of the approved boundaries. Signatures illustrate responsibilities only.

```text
Chosen shape                                Alternative considered
Tasks.submit(project, goal, action_id)       UI.prepare_workspace(project, base)
Tasks.answer(run, request, decision)         UI.reserve_slot(project)
Tasks.stop(run)                             UI.spawn(workspace, permissions)
Tasks.preview(task, target)                 UI.capture_result(run)
Tasks.apply(preview_id)                     UI.integrate(task, target)
```

The chosen interface hides worktree ownership, admission, process lifetime and review validity behind task actions. The UI-driven alternative requires every caller to run the same sequence and loses its coordinator on window close (D12). The tray and WebView both call Tasks. Neither sends arbitrary shell strings, filesystem destinations or SQL to a privileged generic command.

```text
React or tray -> Tasks (validate user action and current state)
                  |-> Storage     short transaction, append transition + update current state
                  |-> Workspaces  prepare or reuse isolated checkout, approved setup
                  |-> Providers   launch, drain streams, return typed observations
                  |<- approval    hold live request in Rust, notify tray or open window
                  |<- usage       associate with run, check budget before more work
                  |-> Storage     save redacted output and final state
                  +-> UI          publish changes after commit, refresh on reconnect

Task = one workspace and conversation, possibly many successive runs
Run  = one attempt, including an explicitly requested verifier

submitted -> preparing -> queued -> starting -> running <-> awaiting approval
                  |                     |           |
                  v                     v           v
             setup failed         reconcile      finished / failed / stopped
                                      |
                              detached / interrupted / unknown

finished builder -> frozen candidate -> optional read-only verification
                 -> preview against target -> user applies -> confirm -> cleanup checks
```

**Persistence and races.** Give task, run and request distinct identities. Claim a launch once and record intent before spawning. A repeated submit or resume must return the existing attempt for that action. Keep SQLite transactions short and never wait on Git, a provider or the user inside one. A crash between spawning and saving process identity is an unknown outcome. Reconcile before retry, keep the worktree and withhold a second writer (D6). Never infer that a missing PID record proves exit.

**Approvals and history.** Rust checks live run and request identity when consuming an answer. A closed window receives the current snapshot and outstanding requests on reopen. Only a live request can authorize work. Store redacted transcripts separately from content-free lifecycle events so deletion survives replay (D18). Bound the UI stream and page old content from disk. A slow or absent UI must not stop draining provider pipes.

**Review and apply.** Identify each preview by repository, target branch and tip, frozen candidate, and resulting tree. Include intended new files and uncommitted edits in the candidate. Compare actual content again before Apply, since the branch tip alone misses unstaged edits. A changed target, candidate or dirty checkout invalidates approval. Bind tests and findings to the exact snapshot they covered. Never present a test of the task tree as a test of a different integrated tree.

Git 2.47.1 help confirms `merge-tree --write-tree` for preview and `update-ref` with an expected old revision. A ref-only update cannot synchronize a checked-out working directory. Locate any checkout of the target, use a checkout-aware operation for that case and verify its final tree, index and branch. Never reset on failure. If Git succeeds but the completion record is lost, reconcile the intended and observed commit before retry or cleanup. External terminals can outlive Cadence. Uncertain use prevents removal under D15.

**Reuse [Layer 1].** Local source inspection found Tauri 2.11.2 managed state, tray events, exit prevention, WebView destruction and IPC channels. Tokio 1.52.3 provides bounded queues, process groups on Unix and child wait. These are available interfaces, not pinned dependencies or validated end-to-end behavior. The repository has no package, CI, installer or update configuration. Packaging and platform support remain unverified.

**Boundary checks.** Keep provider wire formats private to Providers. Keep Git operations private to Workspaces. Group by owner rather than by execution step. Expose task actions instead of pass-through commands. Only Tasks decides state changes. Route tray and window actions through the same checks. Restrict module visibility and check the UI contract against the Rust command definitions. These guard against shallow interfaces, leaked formats, order-dependent calls, forwarding layers, competing writers, duplicate paths, exposed internals and manually synchronized lists.

### R5. Git history on Apply

Finding 6. [INFORMATIONAL] (confidence: 8/10) PLAN.md:154,158,162, Codex review. “Verify a clean non-conflicting apply produces exactly the reviewed tree.” “Retain the task branch, commits and conversation so a follow-up can recreate the workspace.” Both allow more than one history on the target.

Plan baseline: Product D14 A approves local integration of the reviewed content. D15 A retains the task branch. Neither specifies the parents of the target commit.

Runtime evidence: Git 2.47.1 `commit-tree -h` documents multiple parent arguments. The same result tree can be recorded with different parents. This is a history choice only. No integration was performed.

| Commitment | Current | A | B |
|---|---|---|---|
| Target history for an isolated task | Unspecified | One new single-parent commit on target, task commits stay on task branch | One merge commit with target and frozen task revision as parents, task history reachable from target |
| Reopening an integrated task | D15 | Track integrated revision explicitly so earlier edits are not reapplied | Verify integrated revision against recorded merge ancestry |
| Content and authorization | D14 | Exact reviewed tree, explicit Apply, no push, block stale or dirty state | Same |
| Retention | D15 | Retain task branch and commits, all cleanup checks apply | Same |
| Other choices | D13 Local mode, D17 permissions | Unchanged | Unchanged |

Question D8:
Engineering D8 — What should Apply add to Git history?
Cadence, PLAN.md:154–162. A task may have several intermediate commits. Both options integrate the same reviewed files locally and keep the task branch. The choice determines which commits become part of the target branch history and could later be published.
Recommendation: A because it gives each task a single change to review or revert and keeps intermediate commits off the target.
Note: options differ in kind, not coverage — no completeness score.
Net: A gives a shorter target history. B preserves the full development path on the target.

Header: Git integration history

Options:

A) Squash per task (recommended)

Add one local commit per Apply. The original task commits remain on their branch. A follow-up must use the last integrated revision to avoid reapplying old changes. Estimated history handling and checks, human 1–2 days / CC 2–4 hours.

B) Preserve task history

Add a local merge commit linking the reviewed task revision. Git can trace the task's ancestry directly. Intermediate changes, including files removed before review, can become reachable from the target and travel with a future push. Estimated history handling and checks, human 1–2 days / CC 2–4 hours.

State: approved
Actual answer: Engineering D8 A, “Squash per task”.
Accepted scope: Each accepted, nonempty Apply from an isolated task adds one local single-parent commit to the target. Preserve task branch history, the exact reviewed result, explicit authorization, stale and dirty checks, cleanup safeguards and separate publishing consent. Track the last integrated task snapshot per repository, task and target for follow-ups. Local mode and permissions remain unchanged.
History: Previously pending and unanswered. D14 specified content but left target history open.

**Follow-up integration [Layer 1].** Record the frozen task snapshot, old target tip, reviewed result tree and intended squash commit before moving the target. Mark the receipt complete only after verifying Git. Keep the snapshot reachable while needed. For the same task and target, use that snapshot as the explicit three-way base when the recorded squash remains in target history and the task still continues the recorded work. Invalidate the preview if either side was rewritten or the relationship is uncertain. Never silently fall back to the original fork point. An unchanged result adds no commit.

**Bounded Git probe.** In a disposable bare repository, the first task changed file a. After the squash, the target changed a again and the task changed only b. Git 2.47.1 selected the original fork point by default and reported a conflict. `git merge-tree --write-tree --merge-base=<last-task-snapshot>` preserved the newer target a and included the new b. This verifies the merge calculation for that case only. Checkout updates, persistence, hooks and crash recovery still need implementation tests.

### R6. First desktop build audience

Finding 7. [INFORMATIONAL] (confidence: 8/10) PLAN.md:113,125,467, Codex review. “Compare release builds of Cadence and T3 on the same Mac, repository, provider version and workload.” A local release build supports this comparison. The plan leaves delivery to other users unspecified.

Plan baseline: Product D9 A and D10 B establish a Tauri desktop app and a Mac comparison. Distribution, automatic updates and additional platform commitments have no approval.

Runtime evidence: This Mac runs macOS 26.6.2 on arm64. Rust 1.90.0 has the aarch64-apple-darwin target. Xcode, codesign and notarytool are present. No application manifest or CI configuration exists. Signing credentials and Apple account eligibility have not been checked. No build or upload was attempted.

| Commitment | Current | A | B |
|---|---|---|---|
| Delivery of the first Mac build | Unspecified | Build locally from source for the developer | Prepare a signed and notarized package for other Mac users |
| Proof | Engineering D7 A | Local release build, launch and baseline checks | Same plus verification of the distributed artifact on a clean Mac |
| Signing and distribution | Unspecified | External packaging outside the first milestone | Plan Developer ID signing, notarization and clean installation. No actual submission or publication authorized |
| Features, privacy, memory and OS support beyond this build | D1–D18 and engineering D2–D8 | Unchanged, no extra platform or automatic updater selected | Same |

Question D9:
Engineering D9 — Who needs to install the first Mac build?
Cadence, PLAN.md:113,125. A local release build lets you exercise the full workflow and measure memory. Sharing an installable Mac package adds signing, Apple notarization and clean-machine testing.
Recommendation: A because the immediate unknowns are provider behavior, recovery and memory under real workloads.
Note: options differ in kind, not coverage — no completeness score.
Net: A gets the first working build onto your Mac sooner. B lets other Mac users test without building from source.

Header: First Mac build

Options:

A) Local build (recommended)

Produce a release-mode app on your Mac. Test launch, provider discovery, worktrees, recovery and memory there. Others would need to build from source. Estimated packaging work only, human half a day / CC 1–2 hours.

B) Shareable Mac package

Prepare a Developer ID signed and notarized package for testers. Check that it installs and finds the provider CLIs on a clean Mac. This requires signing credentials and adds release maintenance. Estimated packaging work only, human 2–4 days / CC 4–8 hours, excluding account and Apple processing time.

State: approved
Actual answer: Engineering D9 A, “Local build”.
Accepted scope: Build the first release-mode Tauri app locally on the developer’s Apple Silicon Mac. Verify launch, provider discovery, worktrees, recovery and combined memory there. Retain all privacy and feature requirements. External signing, notarized distribution and clean-machine installer testing are outside the first milestone. No upload, publication, automatic updater or additional OS commitment.
History: Previously pending and unanswered. Engineering D9 is a planning decision only.

**Local delivery.** Produce the macOS app bundle from a reproducible source build. Run the packaged app from Finder with the development server stopped. Verify CLI discovery under the GUI environment, which can differ from the terminal. Report a missing binary with its configured path, keep local history accessible and never substitute another provider. Build and retest locally for updates. There is no release pipeline to modify.

Architecture dispositions: Finding 6 accepted in engineering D8 A. Finding 7 accepted in engineering D9 A. No implementation, benchmark or distribution occurred.

## 2. Code quality review

The plan is the only first-party implementation evidence. The following paths and functions are proposed. Keep the four modules inside one Tauri crate. Use plain Rust types for TaskId, RunId, ApprovalId and PreviewId so one cannot accidentally stand in for another. Keep provider payloads and Git plumbing private to their owners.

| Proposed owner | Contract and error boundary |
|---|---|
| `src-tauri/src/tasks/mod.rs` | Own submit, stop, resume, answer and apply. Validate project and task identity, policy, capacity and current state. Return a stable result for a repeated action. |
| `src-tauri/src/providers/{codex,claude}.rs` | Launch by executable and argument vector. Decode bounded frames, drain stderr separately, map protocol errors to a visible failure. Retain the live reply channel in Rust. Never parse approvals from model prose. |
| `src-tauri/src/workspaces/mod.rs` | Resolve the repository and worktree by recorded identity. Use Git machine output with NUL-delimited paths. Distinguish a conflict, a missing executable and an invalid checkout. Only the explicit setup action may interpret an approved shell command. |
| `src-tauri/src/storage/mod.rs` | Own SQLite migrations, transactions and paging. Reject newer unsupported schemas without recreating the DB. Keep blocking SQLite calls off the async executor. |
| `src/App.tsx` and task views | Render snapshots and incremental changes. A dropped subscription triggers a refresh from the last committed sequence. Render untrusted output as text. Reopen a pending approval from Rust, never from cached UI state. |

### Contract checks

8. [CRITICAL] (confidence: 8/10) PLAN.md:180,198, Codex review. “Check permissions on launch and resume.” A recovery path that invokes Providers directly could bypass a revoked trust decision or a provider update. Carry the same checks into submit, resume and the optional verifier. Recheck after waiting in the queue, before exposing any project content. Unsupported modes, stale consent and missing clearance return an actionable blocked reason. No alternate provider is selected. Covered by product D4, D6, D17 and engineering D5–D6.

9. [CRITICAL] (confidence: 8/10) PLAN.md:188,461, Codex review. “Keep transcript content out of lifecycle events so replay cannot restore deleted messages.” A delayed batch could put deleted content back into search. Serialize local deletion with message writes, invalidate the deleted conversation identity and reject late writes for it. Remove transcript and indexed rows together. Rebuild only from surviving transcripts. Preserve task integration records and Git work. Covered by product D18.

10. [INFORMATIONAL] (confidence: 8/10) PLAN.md:104,441, Codex review. “Show reported tokens as they arrive.” Providers may report running totals or per-event changes. Confirm the semantics by version before normalizing counts. Avoid adding repeated totals and avoid treating missing data as zero. Keep provider and run identity on usage records. Covered by product D7. Actual event cadence and pricing availability are unverified.

### State and transaction boundaries

Proposed SQLite keys below describe the invariants. A lifecycle transition and its event commit together. Failure rolls both back. Do not emit a successful UI update on a failed commit. A disk or migration failure must preserve existing files and expose the error. Keep the write transaction short and never hold it while waiting on a child.

```text
project(id, repository identity, local settings)
  -> task(id, project_id, branch, base, worktree, current state)
      -> run(id, task_id, action_id, role, provider, session, process identity, state)
          -> event(run_id, sequence, kind, content-free metadata)
          -> usage(run_id, provider observation identity, counters)
      -> conversation(id, task_id) -> message(conversation_id, sequence, redacted text)
      -> integration(task_id, target, prior target, task snapshot, result tree, commit, state)

claim action + commit intent -> perform effect -> persist observed outcome
                     crash -> reconcile actual effect before another attempt
```

Enforce uniqueness of submission actions, run event sequences and consumption of an Apply preview. Reject competing writers to the same checkout, including Local mode. Reserve capacity before launching. Waiting approvals count while their provider is active. Release the slot on verified exit. When ownership is uncertain, preserve work and reconcile. A failed setup, provider exit or Git error must never be presented as a successful completion.

### Reuse and dispositions

No existing first-party code or tests can be extracted. Estimated lines removed, added and saved by extraction are all zero for implementation and tests. Proposed callers `Tasks.submit` and `Tasks.resume` (PLAN.md:109,206) already belong to one policy owner. Treat resume as an admission with prior session identity. Keep Codex and Claude decoders distinct because a Codex request ID and a Claude permission prompt have different contracts. No generic command runner, second scheduler, separate event service or duplicated UI state machine is warranted.

Findings 8–10 carry forward the cited decisions and their necessary tests. No new behavior selected. The architecture diagram describes logical ownership. To clarify lifecycle, failure and interruption can occur during any external operation. Reconciliation also runs at startup, and a verifier is a separate run with its own permissions.

## 3. Test review

```text
PROPOSED CODE PATHS [GAP]                          USER FLOWS [GAP]
01 startup -> migrate / preserve + report           [→E2E] Launch from Finder, locate CLI
02 submit -> invalid / duplicate / queued / run     [→E2E] Empty input, double send, ten tasks
03 prepare -> new / existing / Local / stop         [→E2E] Parallel edits and resume
04 setup -> skip / consent / run / fail + retry     [→E2E] Approve command or decline changes
05 admission -> trusted / revoked / unsupported     [→E2E] Override one task, revoke in queue
06 preflight -> cleared / missing / failed          [→E2E] Upgrade CLI, see verification block
07 answer -> active / wrong / consumed / stale      [→E2E] Close and answer concurrent prompts
08 decode -> persist / partial / invalid / exit     [→E2E] Slow stream, offline, protocol error
09 usage -> total / delta / unknown / over limit    [→E2E] See usage, queue pauses at limit
10 recover -> attached / detached / stopped / unknown [→E2E] Stop, reboot, resume twice
11 close -> save / tray / reopen / idle exit       [→E2E] Switch chats mid-run and after finish
12 history -> page / delete / late write / rebuild  [→E2E] Search, delete and restart
13 verify -> solo / request / deny / fresh review   [→E2E] Review the frozen candidate
14 apply -> stale / dirty / conflict / exact tree   [→E2E] Accept once, repeat, race target
15 reconcile -> pending / applied / rewritten      [→E2E] Follow up after squash and crash
16 clean -> owned + safe / keep / recreate         [→E2E] Restore task, protect local files
17 sample -> comparable / noisy / regression        [→E2E] Idle, solo and sustained switching
18 judge -> defect / clean / insufficient evidence  [→EVAL] Can the reviewer tell good from bad?
```

The workspace has no AGENTS.md, manifests, application source, test framework or eval suite. A filesystem inventory found only planning and workspace metadata. Git history is unavailable. Coverage is **0/18 proposed path groups** (0/18 code groups, 0/18 user flows). All are gaps, including 17 end-to-end journeys and one model-quality evaluation. No existing tests qualify at any rating. No tests to retire. This is a planning inventory, not an executed suite or line-coverage result.

For each numbered group use the proposed file below. Test narrow input handling at the owning boundary and exercise the full journey against the packaged app. Use temporary repositories and synthetic conversations. Replay fixtures exercise deterministic protocol failures. Confirm actual launches, approvals, opt-outs and lifecycle separately with installed providers in an authorized environment. No real repository content or billing authorization is implied by this review.

**01 Finder launch, missing CLI, bad schema** (PLAN.md:554). Integration and E2E in `qa/packaging.md`. Start the release app from Finder without a dev server. Remove one CLI from discovery. History opens and the missing provider is named. A newer schema is preserved and rejected.
Value: protects=local build and safe startup; fails_when=startup depends on shell PATH or erases newer data; why_new=no existing packaging coverage; seam=none; no_claim=other OS support

**02 Send, double submit, queue** (PLAN.md:150). Integration and E2E in `qa/admission.md` and `src-tauri/tests/admission.rs`. Reject blank or malformed goals. Send a one-character goal twice with one action ID. Get one run. With ten unique tasks and two slots, observe at most two agents and ten different task worktrees.
Value: protects=one launch per action and the capacity limit; fails_when=duplicate clicks launch twice or a queue exceeds capacity; why_new=no existing admission coverage; seam=none; no_claim=load performance

**03 Isolate, resume, Local mode** (PLAN.md:146). Integration and E2E in `qa/workspaces.md` and `src-tauri/tests/workspaces.rs`. Start with a dirty source checkout. Edit the same path in two tasks, then resume one. Original files, branch and index survive. Failed isolation launches no writer. Only explicit Local mode edits the source.
Value: protects=workspace separation; fails_when=a failed worktree falls back to the source checkout; why_new=no existing workspaces coverage; seam=none; no_claim=OS sandboxing

**04 Trust and setup prompts** (PLAN.md:174). Integration and E2E in `qa/setup.md` and `src-tauri/tests/setup.rs`. Two worktrees run approved setup twice in total. Resume runs no setup. Reject changed commands or expanded environment until approved. A failing command leaves work accessible and launches no agent.
Value: protects=setup consent and frequency; fails_when=a changed command runs silently or setup repeats on resume; why_new=no existing setup coverage; seam=none; no_claim=safety of arbitrary user scripts

**05 Queue, revoke, resume** (PLAN.md:180). Integration and E2E in `qa/permissions.md` and `src-tauri/tests/permissions.rs`. Queue while trusted, then revoke before launch. Block on recheck. Confirm Claude trust once across two tasks, invalidate on repository replacement and reject permission escalation from project files.
Value: protects=trust isolation; fails_when=revocation is bypassed by a queued launch or resume; why_new=no existing permissions coverage; seam=none; no_claim=third-party provider security

**06 Update a provider** (PLAN.md:198). Integration and E2E in `qa/privacy.md` and `src-tauri/tests/privacy.rs`. With synthetic data, confirm a local test collector receives a control event. Repeat with opt-outs. Block untested, failed and unsupported versions. A passing check clears only the tested version. Report observation gaps.
Value: protects=version-specific clearance; fails_when=an old check clears an updated CLI or a broken collector passes; why_new=no existing privacy coverage; seam=none; no_claim=absence of all network traffic

**07 Approve, reject, reopen** (PLAN.md:142). Integration and E2E in `qa/approvals.md` and `src-tauri/tests/approvals.rs`. Use two live connections with overlapping request IDs. Close the window and reopen via tray. Answer one prompt twice and reject the other. Each receives exactly its own response. Drop the connection and reject stale replies.
Value: protects=routing and prompt lifetime; fails_when=reply crosses tasks, repeats or grants by closing; why_new=no existing approvals coverage; seam=none; no_claim=reconnection after a supervisor crash

**08 Slow output, malformed data, offline** (PLAN.md:132). Unit, integration and E2E in `qa/providers.md` and `src-tauri/tests/providers.rs`. Replay split frames, unexpected fields, invalid oversized frames, a slow reader, provider failure and network loss. Persist valid output once. Surface failure without freezing or reporting success.
Value: protects=bounded stream handling; fails_when=a malformed event wedges the app or drops completed output; why_new=no existing providers coverage; seam=none; no_claim=live provider protocol compatibility from replay alone

**09 View spend and limits** (PLAN.md:104). Unit, integration and E2E in `qa/usage.md` and `src-tauri/tests/usage.rs`. Replay totals 10, 10, 15 for one run and deltas 10, 5 for another. Each ends at 15. Show unknown prices and subscription usage separately. Reaching the configured threshold blocks new work.
Value: protects=accurate totals and spend admission; fails_when=cumulative events double count or unknown costs display as zero; why_new=no existing usage coverage; seam=none; no_claim=provider invoice accuracy

**10 Stop, crash, reboot, resume** (PLAN.md:208). Integration and E2E in `qa/recovery.md` and `src-tauri/tests/recovery.rs`. Interrupt before and after child registration. Reconcile an alive child, expired session, reused PID and reboot. Never signal an unrelated process. Simultaneous resumes of one stopped attempt create one successor.
Value: protects=no duplicate writer or unsafe kill; fails_when=an uncertain PID triggers a relaunch or kill; why_new=no existing recovery coverage; seam=none; no_claim=provider support for live reattachment

**11 Switch, close, reopen and exit** (PLAN.md:134). Integration and E2E in `qa/lifecycle.md`. Switch through 100 saved conversations during a run. Close and reopen while working or waiting for permission. Closing idle saves drafts and exits. A job finishing while closed saves the result and exits only if still idle.
Value: protects=background ownership; fails_when=unmount stops work, loses drafts or reopens a paid session; why_new=no existing lifecycle coverage; seam=none; no_claim=memory savings

**12 Search and delete** (PLAN.md:190). Integration and E2E in `qa/history.md` and `src-tauri/tests/history.rs`. Search zero, one and 10,000 synthetic messages against exact expected matches. Delete one conversation, deliver a late batch, restart and rebuild search. Deleted text and a test secret stay absent. Other history and Git work survive.
Value: protects=local deletion and redaction; fails_when=a replay or index restores removed data; why_new=no existing history coverage; seam=none; no_claim=forensic erasure or provider deletion

**13 Solo, request review, deny sharing** (PLAN.md:148). Integration and E2E in `qa/verification.md` and `src-tauri/tests/verification.rs`. Send a solo task. Request review on the final diff, including an intended new file. Observe a fresh read-only session on the frozen snapshot without rerunning the builder. Deny cross-provider sharing and observe no second-provider launch.
Value: protects=review isolation and consent; fails_when=a verifier edits files, reads a different snapshot or shares without permission; why_new=no existing verification coverage; seam=none; no_claim=quality of model findings

**14 Preview, stale target, conflict, retry** (PLAN.md:158). Integration and E2E in `qa/apply.md` and `src-tauri/tests/apply.rs`. Preview two tasks changing the same line. Apply one twice. Confirm one single-parent commit with the reviewed tree. Reject the stale second preview, a changed candidate and a dirty target. A refreshed conflict leaves both sides intact.
Value: protects=reviewed content and one local commit; fails_when=double click commits twice or stale work overwrites changes; why_new=no existing apply coverage; seam=none; no_claim=publishing

**15 Resume after squash or interrupted Apply** (PLAN.md:511). Integration and E2E in `qa/apply.md` and `src-tauri/tests/apply.rs`. Change a on the target after squash and b in a follow-up. Preserve new a and apply only b. Interrupt after Git succeeds before the receipt commits. Reconcile once. An unchanged result adds no commit.
Value: protects=incremental follow-ups and recovery; fails_when=old edits are replayed or a retry duplicates the squash; why_new=no existing apply coverage; seam=none; no_claim=all Git filter and hook combinations

**16 Clean, keep, recreate** (PLAN.md:166). Integration and E2E in `qa/cleanup.md` and `src-tauri/tests/cleanup.rs`. Remove a clean integrated worktree, then reopen the retained branch. Repeat with staged, untracked, ignored or changed files, a live terminal, uncertain ownership and unmerged work. Keep every unsafe workspace.
Value: protects=work preservation; fails_when=cleanup removes user files or a live checkout; why_new=no existing cleanup coverage; seam=none; no_claim=visibility into every external process

**17 Compare idle and active memory** (PLAN.md:128). Integration and E2E in `qa/memory.md`. Run matched release workloads on the same Mac. Compare idle and one agent, then stress a large diff and ten start/stop cycles. Record combined and component footprints, peaks and residual children. Treat noisy results as inconclusive.
Value: protects=the combined memory criterion; fails_when=a smaller shell hides larger children or repeated runs leak; why_new=no existing memory coverage; seam=none; no_claim=a win before matched measurements exist

**18 Verifier quality** (PLAN.md:101,148). Matched evaluation in `qa/verifier-eval.md`. Use three synthetic task pairs, each with a deliberately faulty candidate and a clean counterpart. Cover a stale approval, inflated usage from repeated token totals and a cleanup that deletes ignored files. Keep labels and expected evidence hidden from the reviewers. Score detection only if the explanation identifies the actual failing path. Record misses, unsupported findings on clean counterparts, inconclusive responses, usage and elapsed time. Compare with known labels and preserve the first result as a versioned baseline. Use the same provider and model for any comparison of context independence. Report individual cases rather than extrapolating from six examples.
Value: protects=signal quality of independent verification; fails_when=review rubber-stamps bad changes or flags both versions indiscriminately; why_new=no existing eval; seam=none; no_claim=general model superiority

### R7. Verifier evaluation depth

Finding 11. [INFORMATIONAL] (confidence: 8/10) PLAN.md:101,148,619, Codex review. “An optional verifier reads the frozen candidate without becoming a second writer.” Running an isolated reviewer proves separation. It does not establish whether the extra review catches mistakes the builder missed.

Plan baseline: Product D4 A and D8 A allow explicit independent review. D5 B keeps Best-of-N deferred. No automatic review or evaluation spending is approved. Test groups 01–17 are necessary checks for existing decisions. Group 18 originally had two proposed depths.

Runtime evidence: No application, test framework, model evaluation or usage baseline exists. The proposed counts are 3 pairs × 2 candidates × 1 or 2 review contexts. A model review may involve multiple billable requests. Actual usage is unknown.

| Commitment | Current | A | B |
|---|---|---|---|
| Independent review against labeled synthetic examples | No evaluation selected | Six reviews | Six reviews |
| Comparison with the builder reviewing its own candidate | Unspecified | Six additional reviews in the corresponding builder sessions | None |
| Fair comparison | No baseline | Same frozen candidate, task, review prompt, model and tool limits. Retain builder context only for self-review. | Same independent cases and labels, no comparison claim |
| Cost and consent | D4, D7, D8 | Plan only, no live calls authorized | Same |
| Product behavior | D5, D8 | Solo remains default, no Best-of-N or automatic review | Same |

Question D10:
Engineering D10 — Should we compare the verifier with the builder reviewing its own work?
Cadence test plan, PLAN.md:619,682. Six synthetic examples can show which known bugs a fresh reviewer catches. Asking the original builder to review those same changes also tells us what the extra agent contributes.
Recommendation: A because a matched comparison measures additional catches, false alarms and usage directly.
Completeness: A=10/10, B=7/10 for evaluating the benefit of independent review.
Net: A adds six review attempts. B costs less and leaves the benefit over self-review unknown.

Header: Verifier evaluation depth

Options:

A) Matched comparison (recommended)

Run six independent reviews and six self-reviews on the same frozen examples. Compare defects caught, false alarms and usage. This requires retaining the originating builder sessions and adds six review attempts. Estimated preparation, human 1–2 days / CC 2–4 hours.

B) Independent review only

Run the six independent reviews against known answers. This establishes a smaller baseline with fewer model calls, but cannot show what the builder would have caught alone. Estimated preparation, human half a day / CC 1–2 hours.

State: approved
Actual answer: Engineering D10 A, “Matched comparison”.
Accepted scope: Plan six independent reviews and six self-reviews in the corresponding builder sessions. Freeze the same six synthetic candidates. Keep task, review prompt, model, provider and tool limits identical within each pair. Only the self-review retains builder context. Record misses, unsupported findings, inconclusive responses, usage and time. No live model calls, charges, automatic reviews or Best-of-N are authorized.
History: Previously pending and unanswered. Product D4 and D8 approved optional review without determining how to assess it.

Use a hidden answer key. Do not tell either reviewer where a fault was seeded or show either verdict to the other. Confirm the builder context corresponds to the exact frozen candidate and exclude pairs with leaked labels or mismatched inputs. The usage case tests duplicate accounting in Cadence, not an actual provider charge. For each pair record both found, independent only, builder only or neither. Score clean controls separately and report any inconclusive cases explicitly. Six cases provide diagnostic examples only.

Test dispositions: Groups 01–17 are required proof of existing decisions, 18 follows engineering D10 A (finding 11). All 18 remain unimplemented. No retired tests. The local QA artifact lists each group and its limits.

## 4. Performance review

12. [INFORMATIONAL] (confidence: 8/10) PLAN.md:121,134. “Keep history on disk, page older messages on demand and render only visible portions of long conversations and diffs.” Loading one transcript per sidebar row would scale with every conversation. At 100 saved conversations, fetch one page of summaries without message bodies. Use stable ordering with a unique tiebreaker. Page messages by conversation and sequence. Inspect query plans for indexed reads and compare search results with the expected set for empty, small and 10,000-message fixtures. The installed SQLite 3.51.0 has FTS5. Check the bundled build separately.

13. [CRITICAL] (confidence: 8/10) PLAN.md:121,461. “A slow or absent UI must not stop draining provider pipes.” Byte rate and maximum frame size are unknown. Bound bytes as well as item counts. Keep stdout and stderr readers independent of React, batch redacted persistence and let the window catch up by committed sequence. Coalesce redundant display notifications only. Never drop an approval or complete a run with silently truncated output. If storage fails, report incomplete capture and retain the workspace. Measure memory and responsiveness with a slow consumer and with the window closed.

14. [INFORMATIONAL] (confidence: 8/10) PLAN.md:128,463. “Compare actual content again before Apply, since the branch tip alone misses unstaged edits.” Large diffs can force repeated whole-file loads. Page the file list, request visible hunks, and reuse immutable preview results only while their keys remain valid. Always recheck live inputs before Apply. Run blocking Git and SQLite work away from the UI. Surface a stalled operation, keep Stop reachable and reconcile any interrupted writes before retry. File sizes, latency and safe timeout values have not been measured.

| Workload | Measurement plan | Evidence |
|---|---|---|
| Idle and solo | Same Apple Silicon Mac, release builds, pinned repository, provider and workload. Alternate apps across the proposed three runs each. Record combined physical MiB, component breakdown, sample range, settled median and peak. | No build or baseline yet |
| Stress and recovery | Long transcript, large diff, 100 switches, ten start/stop cycles, one minute settling. Record workload sizes, pending bytes, remaining child count and retained memory. | Unmeasured |
| Local history | Compare first and repeat visits, verify query plans and exact search matches before and after deletion. Record SQLite version, dataset and index state. | Engine availability only |

Do not infer a stable tail percentile from three runs. A comparison with overlapping noise, disputed helper attribution or mismatched workloads is inconclusive. Startup, transcript length, concurrency, resident bytes and wall time must be recorded independently. Do not treat smaller installer size as evidence of lower live memory.

Performance dispositions: Findings 12–14 carry forward product D10–D14, D18 and engineering D7 A. Verify under QA groups 08, 11, 12, 14 and 17. No new memory budget or performance claim was introduced.

## Delivery plan

**First working milestone.** Open the packaged app from Finder, select a disposable repository, submit a solo task, and get one isolated branch. Exercise one explicitly authorized provider after its privacy check passes. Close the window during a permission request and reopen from the tray. Resolve the request exactly once. Confirm a restart cannot duplicate the run. This milestone proves the riskiest control path before polishing the UI. It does not substitute for the second provider, recovery, integration or release checks.

**Next milestone.** Exercise both providers under the same trust and admission rules. Verify consent before sharing any candidate. Review a frozen change, apply it once, and reopen it after cleanup to make an incremental follow-up. Prove conflict and failure behavior using a disposable repository.

**Release evidence.** Execute the QA plan, including the matched verifier evaluation when authorized. Compare the packaged app with T3 using the approved combined footprint. Keep the observed results separate from proposed behavior. If a provider cannot demonstrate its controls, keep that provider blocked. An offline replay can exercise the UI but cannot clear the provider.

### Approval audit

| Record | Actual answer | Scope carried forward |
|---|---|---|
| Engineering D1 | B | Existing plan, no new product discovery |
| Engineering D2, D3 | A, B | External terminal, one Rust runtime and four modules |
| R1a, R1b | Engineering D4 A, D5 A | Codex per active run, Claude repository trust |
| R2 | Product D6 A, D12 A and engineering D4 A | Reconcile before resuming, no duplicate writer |
| R3, R4 | Engineering D6 A, D7 A | Block untested upgrades, compare combined footprint |
| R5, R6 | Engineering D8 A, D9 A | One squash commit per Apply, local Mac release build |
| R7 | Engineering D10 A | Six matched synthetic pairs, no live execution authorized |
| Findings 8–10 and 12–14 | Product D4, D6–D7, D10–D14, D17–D18 and engineering D4–D7 | Necessary admission, deletion, accounting and performance checks |

Approval readiness: PASS for the planning decisions above. No product build, upload or billed evaluation authorized.

### NOT in scope

- Best-of-N remains deferred by product D5 B until verification and cost controls have evidence.
- Embedded terminal support remains deferred by engineering D2 A. Open the existing terminal for the task.
- External distribution is outside the first milestone under engineering D9 A. No signing credential access, notarization, publishing or updater work.
- The earlier T3 integration, autonomous lanes and board are historical context or longer-term ideas. No approved work depends on them.

### What already exists

At engineering review time there was no Cadence implementation, existing test suite, Git baseline or packaging pipeline. Reuse the installed Git CLI for worktrees and merge calculations, SQLite for local storage, Tauri for window and tray lifecycle and Tokio for child I/O. Use the installed provider protocols only after capability checks. Cached source and CLI help establish interface availability only. The engineering inputs, earlier product decisions and deferred work remain in this document and [TODOS.md](TODOS.md).

### Failure modes

| Entry point | Failure | User-visible handling and proof |
|---|---|---|
| Finder startup | Missing binary or unsupported database | Show the specific failure, preserve existing data and never substitute another provider. QA 01 |
| Task submission | Double click, dirty checkout, failed setup | Reuse action identity, preserve the source and offer explicit retry for setup. QA 02–04 |
| Provider admission | Changed permissions, unsupported mode or unverified update | Explain the block before exposing content. QA 05–06 |
| Request handling | Wrong reply, stream error, missing usage | Reject stale answers, mark interruption, preserve known output and show unknown charges. QA 07–09 |
| Recovery and tray | Surviving process, lost channel or reordered window events | Show detached or unknown, prevent a duplicate writer and reopen live prompts once. QA 10–11 |
| Local storage | Delayed writes or full disk | Reject deleted conversation writes, report incomplete capture and preserve the workspace. QA 08, 12 |
| Independent review | Opt-in absent, stale report or weak findings | Withhold transfer, identify the reviewed snapshot and distinguish inconclusive evidence. QA 13, 18 |
| Integration | Stale target, Git conflict or crash after commit | Invalidate preview, preserve both sides and reconcile the receipt. QA 14–15 |
| Cleanup | Untracked content or open external terminal | Keep the checkout and show the reason. QA 16 |
| Performance | Child leak or uncertain attribution | Report release check failed or inconclusive. QA 17 |

Carry the lifecycle diagram into the Tasks module, approval identity flow into Providers and the squash receipt flow into Workspaces. Keep these diagrams next to future code that changes the corresponding rule.

### Worktree parallelization strategy

Planning only. When a repository exists, use separate worktrees for disjoint modules. No worktrees have been created for implementation.

| Step | Modules touched | Depends on |
|---|---|---|
| T1 | Desktop shell and task contract | None |
| T2 | Storage and migrations | T1 |
| T3 | Workspaces and setup | T1 |
| T4 | Providers and provider checks | T1 |
| T5 | Tasks and runtime integration | T2, T3, T4 |
| T6 | Desktop and tray | T5 |
| T7 | Workspace integration and task coordinator | T5 |
| T8 | Verification and review UI | T6, T7 |
| T9 | Local release and measurements | T8 |

Start T1 sequentially. Run T2, T3 and T4 in parallel after the command contract is fixed. Merge all three, then T5. Run T6 and T7 in parallel against the agreed interface. Merge both before T8, then T9. Assign the Tauri entry point to T6 and the task coordinator to T7 during the second parallel stage. Sequence shared manifest and migration changes with their owner. No extra PRs required solely to create work lanes.

## Implementation Tasks

Planning estimates assume one developer or a coding assistant with human review. They include local checks, exclude service delays and vary with provider compatibility. Paths are proposed, not files already created. Each task carries its associated QA requirements.

- [ ] **T1 (P1, human ~2d / CC ~4h)** — Desktop — Start the local release app and define typed task actions
  - Surfaced by Architecture 7 and QA 01.
  - Proposed paths `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json`, `src-tauri/src/lib.rs`, `src/App.tsx`, `qa/packaging.md`.
  - Verify by the following check. Launch from Finder without a dev server. A missing provider is named, never silently replaced.

- [ ] **T2 (P1, human ~3d / CC ~6h)** — Storage — Persist task state, actions and deletable conversations atomically
  - Surfaced by Code quality 9, performance 12 and QA 12.
  - Proposed paths `src-tauri/src/storage/mod.rs`, `src-tauri/migrations/001_initial.sql`, `src-tauri/tests/history.rs`.
  - Verify by the following check. Rollback a failed migration and interrupted write. Delete a transcript, replay late output, rebuild search and verify absence.

- [ ] **T3 (P1, human ~3d / CC ~6h)** — Workspaces — Isolate tasks, authorize setup and open the correct external terminal
  - Surfaced by Scope D2, QA 03–04 and 16.
  - Proposed paths `src-tauri/src/workspaces/mod.rs`, `src-tauri/tests/workspaces.rs`, `src-tauri/tests/setup.rs`.
  - Verify by the following check. Check ten distinct branches, failed setup, Local mode and unchanged source checkout. Open a path containing spaces.

- [ ] **T4 (P1, human ~5d / CC ~10h)** — Providers — Verify CLI identity, approvals and privacy before project access
  - Surfaced by Scope 1, 2, 4 and QA 05–08.
  - Proposed paths `src-tauri/src/providers/mod.rs`, `src-tauri/src/providers/codex.rs`, `src-tauri/src/providers/claude.rs`, `src-tauri/tests/privacy.rs`, `src-tauri/tests/approvals.rs`.
  - Verify by the following check. Use synthetic data for privacy controls and malformed transcripts. Prove distinct prompt routes and blocked upgrades. A failed or missing control cannot pass.

- [ ] **T5 (P1, human ~4d / CC ~8h)** — Tasks — Admit, supervise, account for and reconcile each run once
  - Surfaced by Scope 3, code quality 8 and 10, QA 02, 09–10.
  - Proposed paths `src-tauri/src/tasks/mod.rs`, `src-tauri/tests/admission.rs`, `src-tauri/tests/recovery.rs`, `src-tauri/tests/usage.rs`.
  - Verify by the following check. Check two active slots across ten tasks, one result per action, stale permissions, stop and resume under crash injection.

- [ ] **T6 (P1, human ~4d / CC ~8h)** — Desktop — Connect the conversation, approval tray and paged history
  - Surfaced by Performance 12–13 and QA 07–12.
  - Proposed paths `src/App.tsx`, `src/Conversation.tsx`, `src-tauri/src/lib.rs`, `qa/lifecycle.md`.
  - Verify by the following check. Switch among 100 conversations, close during approval, reopen and respond once. Check slow rendering, search and idle exit.

- [ ] **T7 (P1, human ~4d / CC ~8h)** — Workspaces — Freeze, preview, squash and recover exact changes before cleanup
  - Surfaced by Architecture 6, performance 14 and QA 14–16.
  - Proposed paths `src-tauri/src/workspaces/integration.rs`, `src-tauri/src/tasks/mod.rs`, `src-tauri/tests/apply.rs`, `src-tauri/tests/cleanup.rs`.
  - Verify by the following check. Reproduce the follow-up probe, raced Apply and interrupted commit. Retain ignored files, open worktrees and uncertain ownership.

- [ ] **T8 (P1, human ~3d / CC ~6h)** — Verification — Bind optional read-only review to the candidate and prepare matched cases
  - Surfaced by Test 11 and QA 13, 18.
  - Proposed paths `src-tauri/src/tasks/verify.rs`, `src/Review.tsx`, `src-tauri/tests/verification.rs`, `qa/verifier-eval.md`.
  - Verify by the following check. Check opt-in, frozen snapshot, denied sharing and identical paired inputs. Live reviews require separate authorization.

- [ ] **T9 (P1, human ~2d / CC ~5h)** — Release — Measure the packaged Mac workflow and reconcile provider resources
  - Surfaced by Scope 5, architecture 7, performance 12–14 and QA 17.
  - Proposed paths `qa/memory.md`, `qa/packaging.md`, `qa/lifecycle.md`.
  - Verify by the following check. Report matched combined and component memory, attribution limits, latency and remaining children. Do not claim a win from an inconclusive run.

### Reality check

```text
REALITY: premise-table finding unverified=4 approvals after reopen, privacy enforcement, memory advantage, crash reconnection PLAN.md:235-241
REALITY: already-done finding local plan only, no Git base or implementation history to compare PLAN.md:14
REALITY: surface-check pass checked both local provider help surfaces, app-server schema and Git preview support PLAN.md:243-244
REALITY: binding-decisions pass revised isolation applies to solo tasks too PLAN.md:146
REALITY: numbers pass measured values await builds, run counts are proposed inputs PLAN.md:125-128
REALITY: deferred-asks pass no linked issue, Best-of-N remains deferred TODOS.md:5
REALITY: pr-count pass no ship policy, assume one PR per wave when version control exists PLAN.md:215
REALITY: prior-art finding native Git worktree and merge-tree available, tracker search unavailable PLAN.md:465
REALITY: transaction-semantics finding short SQLite write transactions separated from child launch, crash proof outstanding PLAN.md:459
REALITY: contract-assumptions finding confirm two-way approvals on both installed providers before relying on them PLAN.md:180
REALITY: units pass combined physical footprint in MiB and wall time kept separate PLAN.md:128
REALITY: perf-table finding no release builds, baseline or peak measurements yet PLAN.md:128
REALITY: recall finding history search against expected matches before and after deletion planned PLAN.md:664
REALITY: dependency-fallback pass unsupported permissions block launch PLAN.md:180
REALITY: obligation-tiers pass personal Mac build required, external distribution outside first milestone PLAN.md:551
PLAN_REALITY: phase=eng rows=15/15 missing=none unverified=4 verdict=complete
```

### Unresolved decisions that may bite you later

No outstanding engineering choices in this review. Four premises still need runtime evidence. The independent review could not start without a Git root. The specified native fallback requires a Plan agent type and TaskStop, which are unavailable here. No outside review credit. Re-run the independent check in the intended repository when available.

### Completion summary

- Scope Challenge reduced per recommendation. Five scope findings have recorded dispositions.
- Reality rows 15/15. Four unverified premises.
- Architecture 2 findings, code quality 3, test diagram 18 gaps, performance 3. Total 26 implementation and verification items counted by the review.
- NOT in scope and What already exists are documented. Two existing deferrals recorded in the backlog, zero new TODO choices.
- Zero unhandled silent failure paths identified in the proposed design. All implementation evidence remains outstanding.
- Zero open planning decisions. Outside voice unavailable, no external submission.
- Three parallel lanes at maximum, five tasks eligible for grouped work, four sequential.
- Lake Score 1/1 for the scored choice, engineering D10 A. Other decisions differed in kind.

### Suppressed findings

None at the time of the engineering review.

## Desktop design review in progress

**Current direction — dark theme and one UI library.** [Interactive dark workspace](designs/dark.html) combines the conversation, Needs you filter and review pane. The user selected Graphite for the desktop build. The sidebar can collapse and consecutive activity entries share an expandable summary. Approvals and errors remain visible. Midnight and Pine use identical controls, layout and sample tasks. The dark direction and consistent library are user requirements. The implementation uses Tabler.

Use the [Tabler](https://tabler.io/) family for the React desktop UI. The offline mockup includes selected styles from [Tabler Core 1.8.4](https://www.npmjs.com/package/@tabler/core/v/1.8.4) and outline SVGs from [Tabler Icons 3.59.0](https://www.npmjs.com/package/@tabler/icons/v/3.59.0) with their MIT notices. Use the same source for navigation, buttons, forms, lists, badges, dialogs, progress meters, alerts and icons. Compose task rows, messages and code diffs using those primitives and shared theme colors. Use the Tabler waveform as a provisional Cadence symbol and Tabler's OpenAI and Claude marks for provider identity. Use a text label when a brand mark is unavailable. Keep native window controls platform-owned.

Bundle only the components and icons used by the app. Avoid remote fonts, icon services and CDN requests. Keep keyboard focus visible, accompany status colors with text and check dark surfaces in conversation, review, approval and low-budget states. The mockup uses local sample data. The native build uses Tauri 2 and React 19.

[Market research and test plan](designs/ui-research.md) · [Four illustrative scenarios](designs/research.html). The recommendation to test is one conversation with a “Needs you” filter and an optional changes pane. This remains a hypothesis. The research also updates the earlier telemetry and competitor evidence with upstream sources.

[Interactive desktop mockups](designs/cadence.html) use sample data. The three layouts show the same task at the same point in review. The design choice is open.

| Direction | Main interaction | Tradeoff |
|---|---|---|
| A · Focus | Work in one conversation, then open changes on demand | Recommended starting view for solo work. Inspecting a diff takes one click. |
| B · Review | Read the conversation alongside a file diff | Easier to check changes. Narrow windows switch between chat and diff. |
| C · Queue | Filter parallel tasks and act on the selected task | Approvals are easy to find. The conversation has less room. |

Start with one agent and a dedicated task worktree. Show the branch, permission state and reported usage. Keep Verify optional and separate from Apply. Switching views should preserve the task and draft without mounting extra conversations. The prototype switches layouts for comparison only.

### Low-token popup requested by the user

Extend product D7 and QA group 09. The user requested a small warning before tokens run out. **Proposed default** is one warning at 90% used, including when the first reliable update is already above that threshold. No action or extra agent starts automatically.

| Limit | What to show | When another warning is eligible |
|---|---|---|
| Task token budget | Remaining tokens and configured cap, based on normalized usage including review | New task or changed cap |
| Provider account allowance | Provider, percentage remaining, window and local reset time when reported | New account, limit or confirmed quota window, shared across tasks |
| Conversation context | Remaining space in this session when the provider reports it | New session or confirmed context reset |
| Unknown limit | Reported usage if available, otherwise “Unknown” | Wait for a reliable denominator or provider percentage |

Use the existing local usage records to deduplicate warnings across repeated totals, late events, task switches and restarts. Ignore stale windows. Never convert an account percentage into a token count or dollar estimate. At a configured task cap, show a distinct paused state and block new steps. An in-flight request can finish and exceed the cap. The early warning alone never pauses work.

Show the warning above the input without obscuring approvals, moving focus or interrupting typing. Use a polite screen-reader announcement, readable text in addition to color, **View usage**, and dismissal by × or Escape. Keep the meter visible after dismissal. When the window is closed, use a tray indicator without task text. Keep all notification state local.

**Acceptance checks for group 09** — Replay 89%, 90%, repeated 90% and 94% across reconnects. Expect one warning. Jump directly to 100% and show only the cap state. Verify one shared account warning across ten tasks, a fresh warning in a new window, and no alert for an unknown limit. Check keyboard dismissal while typing, focus return from usage details, narrow layouts, pending approvals and the closed-window tray. These checks require the desktop implementation. The mockups simulate representative states.

## GSTACK REVIEW REPORT

| Review | Trigger | Why | Runs | Status | Findings |
|--------|---------|-----|------|--------|----------|
| CEO Review | `/plan-ceo-review` | Scope & strategy | 0 logged | Unverified | Product decisions recorded in plan |
| Outside Review | Claude Code via Codex | Independent 2nd opinion | 1 | Unavailable | No Git root or supported native fallback |
| Eng Review | `/plan-eng-review` | Architecture & tests (required) | 1 | ISSUES OPEN | 26 items including 18 unimplemented test groups, 0 unhandled silent gaps |
| Design Review | `/plan-design-review` | UI/UX gaps | 0 | In progress | Graphite layout with XY-Zed colors and typography. The usage card shows task and provider limits, with warnings at 90%. |
| DX Review | `/plan-devex-review` | Developer experience gaps | 0 | Not run | No logged review |

**OUTSIDE COVERAGE:** Codex host, Claude Code provider, plan-review phase unavailable. No independent result.
**VERDICT:** Engineering choices settled. Implementation evidence outstanding. Eng review required.
Graphite selected. See README for current test coverage and remaining work.
