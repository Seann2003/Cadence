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

## Project settings

The gear beside the project sets the permission default. Override it in New task or via the permission button beside the composer. Read-only blocks agent edits. Supervised Codex can write within its workspace and request escalations. Supervised Claude has read and search tools, asks before each file edit and has no shell. Reviewers run separately from builders. The Claude reviewer has no tools.

Grant Claude access separately per folder or repository. Git access includes Cadence worktrees at different revisions. Revoking access blocks new turns and resumes. Stop any active turn separately. Repository identity changes invalidate prior permission. The provider stays fixed for a task.

An optional, explicitly approved shell command runs before the first builder turn in each newly created or restored worktree, including read-only tasks. Setup uses /bin/sh with temporary HOME and TMPDIR and a fixed PATH including Homebrew. Scripts can change across revisions, use the network and access your files. The command is stored locally. Keep secrets out of it. A failure or five-minute timeout preserves the files. **Retry setup** runs only the command.

## Usage and supervision

- Hover over or focus **Used** at the bottom of the sidebar. Click to pin it. Escape closes it. Switch between used and remaining percentages. The gauge is the selected task and the provider icon represents the tightest reported window for that provider. A dash indicates missing data.
- Hover reads local data. The refresh icon asks Codex for account windows and reset credits using an empty temporary folder without starting a model turn. Window data requires a provider-reported user ID, percentage and reset time. The countdown reflects the last report. Available resets are informational. Claude windows appear when the CLI reports account, utilization and reset details during a turn.
- Open **Task tokens** in the card to adjust the task cap. New turns pause at the cap. A running turn may overshoot. Dismissible 90% warnings cover the selected task and shared account windows separately. Reviewer usage contributes to the task total. Costs remain unknown.
- Click the running and queued counts in the card to set the global limit from 1 to 10 while idle. The default is two. Approval waits use a slot. **Needs you** lists decisions and interruptions across projects. The task menu opens Terminal or clears local history.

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
- The real Codex account-only check returned one current usage window. To repeat it with a signed-in account, run `cargo test --manifest-path src-tauri/Cargo.toml --release live_limits -- --ignored`. Paid turns, authenticated Claude usage and remote cloning remain unverified. The [memory checks](qa/memory.md) cover a local measurement and synthetic scrolling. A matched T3 comparison is pending.
- The [roadmap](PLAN.md) still includes cross-provider review, project-specific concurrency and context-window warnings.
