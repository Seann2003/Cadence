# Cadence

A local macOS desktop built with Tauri, React, SQLite, Tabler Core and Tabler Icons. The Graphite layout uses the [XY-Zed](https://github.com/zarifpour/xy-zed) palette by Daniel Zarifpour, with locally bundled IBM Plex Sans and Lilex from [Zed’s font assets](https://github.com/zed-industries/zed/tree/d4b102c50767f554c14c0744eb3b71f249d33d3a/assets/fonts). The [theme license](public/XY-Zed-LICENSE.txt) and [IBM Plex](public/fonts/license.txt) and [Lilex](public/fonts/OFL.txt) licenses ship with the assets.

## Try it

Open [Cadence.app](src-tauri/target/release/bundle/macos/Cadence.app) on this Mac. The locally signed bundle is built for Apple Silicon.

1. **Add project** opens a local folder, creates an empty folder, or clones from an HTTPS or SSH Git URL or a GitHub owner/repository. Use trusted projects. Local Git filters and project settings can run programs. Cloning uses existing Git credentials and known SSH hosts. Choose a new folder name. A failed clone can leave the folder behind.
2. Cadence never initializes Git or makes an initial commit. **Local folder** tasks work directly in the selected folder, one at a time. They skip setup, patch review, Apply and cleanup. Back up important files before allowing edits. If you initialize Git and commit on your own, open the repository root again to use worktrees for new tasks. Existing local tasks continue to use the original folder.
3. **⌘P** switches projects. Filter by name or path and use arrows and Return. ⌘1 through ⌘9 select a project directly. ⌥⌘N selects **No project** and leaves running tasks alone. The selected project persists locally. ⌘N creates a task, ⌘K searches titles, paths and transcript words, and ⌘\ toggles the sidebar.
4. In **New task**, choose a project, Codex or Claude, permissions and an optional token limit. A Git project needs a commit. Its tasks get a branch and worktree from HEAD. Uncommitted files stay behind. Sending a message starts one builder after confirmation. The selected provider receives project context and charges may apply.
5. **Changes** previews the result on the original checkout’s current branch, including non-ignored new files. Check the patch for secrets. **Ask reviewer** sends that exact patch and an editable goal to a fresh read-only session with the selected provider. Its answer appears in the conversation. Review is optional and cannot approve or apply a change.
6. **Apply locally** rechecks the task and target before fast-forwarding the original checkout to a single-parent commit. A dirty target, conflict or stale patch blocks Apply. Refresh to review new changes. Cadence retains the task branch and integrated snapshot. After Apply it removes only an idle, clean, verified Cadence worktree with the exact integrated commit tree. Dirty, ignored, untracked or uncertain work stays in place. Opening Changes, Terminal or a follow-up can recreate a removed worktree from its retained branch. Opening Changes reconciles an interrupted Apply. Nothing is pushed. Keep other Git writers idle during Apply.

## Sidebar and CLI sessions

**All** groups Claude and Codex tasks by project, including linked Git worktrees. Select the funnel or switch projects with ⌘P to focus on one project. **Needs you** shows approvals and interruptions across projects. Expand a project to see the first four tasks plus active, selected, unread and blocked tasks. A teal dot marks a reply until the latest messages are displayed in a focused window. Use **Show more** for older history.

**CLI sessions → Show CLI sessions** turns on local discovery. It starts off. The sidebar checks up to 500 recent entries per provider on launch, focus, project changes or manual refresh. Codex uses the local `state_5.sqlite` index under `CODEX_HOME` or `~/.codex` for CLI and editor sessions. Claude Code uses bounded excerpts from top-level session files under `~/.claude/projects`. Titles can contain prompt text. Search includes these titles and paths. Missing, malformed or unsupported records can be skipped. CLI history does not report live status.

Choose an entry, check the folder and select **Resume in Cadence** to register the project and link a task. Git tasks start from the current commit in the original checkout. Local tasks use the original folder directly. On your first confirmed message the same provider forks the conversation, leaving the original session untouched. Earlier messages stay in the CLI. Claude access, task permissions and spending controls still apply. Turning off discovery hides the external list and keeps linked tasks. Clearing a task's history drops its link, so the original can appear again on refresh.

## Project settings

The gear beside the project sets the permission default. Override it in New task or via the permission button beside the composer. Read-only blocks agent edits. Supervised Codex can write within its workspace and request escalations. Supervised Claude has read and search tools, asks before each file edit and has no shell. Reviewers run separately from builders. The Claude reviewer has no tools.

For read-only Codex tasks and reviews, Cadence disables hooks, plugins, apps and configured MCP servers. It checks the thread’s server status before sending a prompt. Supervised Codex retains configured extensions. Helpers can write files outside the model’s sandbox, so use supervised mode only with trusted extensions.

Grant Claude access separately per folder or repository. Git access includes Cadence worktrees at different revisions. Revoking access blocks new turns and resumes. Stop any active turn separately. Repository identity changes invalidate prior permission. Once a builder has a saved session, changing providers requires a new task.

Open the model menu in the message bar to search the signed-in CLI’s catalog. Click a model and choose a supported reasoning level. Star favorites locally or use ⌘1 through ⌘9 while the picker is open. Fast can consume more credits. Cadence saves the choice for this task. The paperclip inserts a relative file reference and the microphone asks macOS to start Dictation.

By default, reviews use the builder’s provider in a fresh session. Enable **Allow cross-provider review** in the Git project’s settings to choose a different provider when confirming a review. That provider receives the displayed patch and goal, uses its own defaults and may charge separately. The builder keeps its original session. Claude access is still required for any Claude review.

An optional, explicitly approved shell command runs before the first builder turn in each newly created or restored worktree, including read-only tasks. Setup uses /bin/sh with temporary HOME and TMPDIR and a fixed PATH including Homebrew. Scripts can change across revisions, use the network and access your files. The command is stored locally. Keep secrets out of it. A failure or five-minute timeout preserves the files. **Retry setup** runs only the command.

## Usage and supervision

- Hover over or focus **Used** at the bottom of the sidebar. Click to pin it. Escape closes it. Switch between used and remaining percentages. The gauge is the selected task and the provider icon represents the tightest reported window for that provider. A dash indicates missing data.
- Hover reads local data. Refresh requests the selected provider’s account windows from an empty temporary folder without sending a model prompt. Claude skips the local transcript scan. Windows depend on provider support and expire at the reported reset time.
- Open **Task tokens** in the card to adjust limits. Dismissible warnings appear at 90% of a task token limit, a reported account window or the builder’s reported context window. These measure different things. Reviews count toward the task total and leave the builder’s context unchanged.
- **Estimated cost** combines reported per-turn API costs with an optional fallback USD rate per million unpriced tokens. The rate also applies to earlier unpriced usage. Subscription billing can differ. A spending limit requires a fallback rate. Token and spending limits pause new turns and reviews. An active turn can overshoot.
- Click the running and queued counts to set a global limit from 1 to 10 while idle. The default is two. Git projects can set a lower limit in project settings. Approval waits occupy slots. Detached processes after a restart are outside these counters.
- **Needs you** lists decisions and interruptions across projects. The task menu opens Terminal or clears local history. Long conversations load in pages of up to 60 messages.
- **Provider and privacy** samples established TCP peers for verified task provider processes every four seconds while open. It saves no connection history. Helpers, UDP and short connections can be missed. An address alone cannot establish direction or purpose.

Closing the window during a run keeps the supervisor in the menu bar. On launch and every 30 seconds, Cadence checks uncertain process groups against the macOS boot session and process identity. **Detached** and **Check workspace** block duplicate launches. Use **Recheck** to check sooner. **Interrupted** allows an explicit resume when a session exists. No prompts replay automatically. If a session has expired, the files remain available. Clearing local history discards the session link.

## Build and test

Use the macOS command line tools, Node 22.22 or later, npm, Python 3 and Rust 1.90 or later.

```sh
npm ci
npm test
npm run package
codesign --verify --strict --deep src-tauri/target/release/bundle/macos/Cadence.app
```

Use `npm run desktop` for local development. Close the packaged app first. Both share a single-instance lock and data under `~/Library/Application Support/local.cadence.desktop`. The SQLite file and task trees are kept there. Clearing a conversation retains Git work and provider-side history. Storage relies on OS permissions. Redaction catches common credential patterns only. Keep secrets out of prompts.

## Safety and limits of this build

- Cadence has no analytics, updater or remote UI assets. The provider can send project context outside the machine. A worktree is not a security sandbox. Approving a command can grant access beyond the worktree.
- This build pins the tested native Apple Silicon digests for Codex 0.177.4 and Claude Code 2.1.346. Sign in through the CLI. Claude launches with restricted settings and telemetry opt-outs. Managed policy may still apply. The [Claude control](qa/claude_privacy.py) uses synthetic loopback turns. The macOS check in [qa/privacy.py](qa/privacy.py) uses a disposable home, outbound sandbox restriction and loopback collector. Pass the absolute path of the **native executable** as its sole argument. The test requires logs, metrics and traces with the control enabled and none with opt-outs. Before updating the allowlist in [provider.rs](src-tauri/src/provider.rs), review protocol changes and repeat the control. It tests specific controls, not all network activity.
- The automated suite covers isolated worktrees, local folder safety, database migration and rollback, transcript deletion, stale and conflicting integrations, follow-up commits, interrupted Apply, usage windows and approval isolation. The optional [desktop smoke test](qa/desktop.cjs) exercises the compiled UI with synthetic Tauri responses. Run it with Node after building, with Playwright on the module path and Chrome installed.
- Git previews write temporary index contents to the local Git object store. Confirmed snapshots remain under refs/cadence/snapshots. The UI caps Git output at 1 MiB and reviewer patches at 96 KB. Use Terminal for unsupported files or conflicts. Redaction and checks for common secret filenames are incomplete.
- Signed-in checks returned a Codex usage window, [Claude five-hour and seven-day windows](qa/claude-usage.md) and model catalogs for both providers. Both completed [live two-turn conversations](qa/live-turns.md) through the Rust supervisor. The [independent review evaluation](qa/verifier-eval.md) used six synthetic patches. Repeating these live checks can incur charges.
- The [ten-task stress test](qa/stress.md) and [native window and tray test](qa/lifecycle.md) use synthetic providers. Native Dictation and remote cloning remain unverified. The [memory checks](qa/memory.md) cover local sampling and synthetic scrolling. macOS Keychain prompts interrupted the matched T3 comparison, so it remains inconclusive.
