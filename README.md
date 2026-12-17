# Cadence

A local macOS desktop built with Tauri, React, SQLite, Tabler Core and Tabler Icons. The Graphite layout uses the [XY-Zed](https://github.com/zarifpour/xy-zed) palette by Daniel Zarifpour, with locally bundled IBM Plex Sans and Lilex from [Zed’s font assets](https://github.com/zed-industries/zed/tree/d4b102c50767f554c14c0744eb3b71f249d33d3a/assets/fonts). The [theme license](public/XY-Zed-LICENSE.txt) and [IBM Plex](public/fonts/license.txt) and [Lilex](public/fonts/OFL.txt) licenses ship with the assets.

## Try it

Open [Cadence.app](src-tauri/target/release/bundle/macos/Cadence.app) on this Mac. The locally signed bundle is built for Apple Silicon.

1. **Add project** opens a local folder, creates an empty repository on main, or clones from an HTTPS or SSH Git URL or a GitHub owner/repository. Use trusted projects. Local Git filters and project settings can run programs. Cloning uses existing Git credentials and known SSH hosts. Choose a new folder name. A failed clone can leave the folder behind.
2. Plain folders get a file list for confirmation before initializing Git. Check it carefully and exclude secrets in .gitignore. Confirming makes a first local commit with the listed files as they exist at confirmation time. No code is published. An existing repository must have a commit.
3. **⌘P** switches projects. Filter by name or path and use arrows and Return. ⌘1 through ⌘9 select a project directly. ⌥⌘N selects **No project** and leaves running tasks alone. The selected project persists locally. ⌘N creates a task, ⌘K searches titles, paths and transcript words, and ⌘\ toggles the sidebar.
4. In **New task**, verify the project, enter a title and optionally set a token limit. Each task gets a branch and worktree from HEAD. Uncommitted changes stay behind. Only sending a message starts a builder. Confirm the transfer to your signed-in Codex account before sending. Charges may apply.
5. **Changes** previews the result on the original checkout’s current branch, including non-ignored new files. Check the patch for secrets. **Ask reviewer** sends that exact patch and an editable goal to a fresh read-only Codex session. Its answer appears in the conversation. Review is optional and cannot approve or apply a change.
6. **Apply locally** rechecks the task and target before fast-forwarding the original checkout to a single-parent commit. A dirty target, conflict or stale patch blocks Apply. Refresh to review new changes. Cadence retains the task branch and worktree and records the integrated snapshot for follow-ups. Opening Changes reconciles an interrupted Apply. Nothing is pushed. Keep other Git writers idle during Apply.

## Usage and supervision

- Hover over or focus **Used** at the bottom of the sidebar. Click to pin it. Escape closes it. Switch between used and remaining percentages. The gauge is the selected task and the OpenAI mark represents the tightest reported Codex window. A dash indicates missing data.
- Hover reads local data. The refresh icon asks Codex for account windows and reset credits using an empty temporary folder without starting a model turn. Window data requires a provider-reported user ID, percentage and reset time. The countdown reflects the last report. Available resets are informational.
- Open **Task tokens** in the card to adjust the task cap. New turns pause at the cap. A running turn may overshoot. Dismissible 90% warnings cover the selected task and shared account windows separately. Reviewer usage contributes to the task total. Costs remain unknown.
- Click the running and queued counts in the card to set the global limit from 1 to 10 while idle. The default is two. Approval waits use a slot. **Needs you** lists decisions and interruptions across projects. The task menu opens Terminal or clears local history.

Closing the window during a run keeps the supervisor in the menu bar. A crash may leave an ambiguous task locked as **Check workspace**. Preserve its files and verify the process manually before starting any other work there.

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
- This build allows only the tested native Codex 0.177.4 executable digest. The macOS check in [qa/privacy.py](qa/privacy.py) uses a disposable home, outbound sandbox restriction and loopback collector. Pass the absolute path of the **native executable** as its sole argument. The test requires logs, metrics and traces with the control enabled and none with opt-outs. Before updating the allowlist in [provider.rs](src-tauri/src/provider.rs), review protocol changes and repeat the control. It tests specific controls, not all network activity.
- The automated suite covers isolated worktrees, plain-folder imports, database migration and rollback, transcript deletion, stale and conflicting integrations, follow-up commits, interrupted Apply, usage windows and approval isolation. The optional [desktop smoke test](qa/desktop.cjs) exercises the compiled UI with synthetic Tauri responses. Run it with Node after building, with Playwright on the module path and Chrome installed.
- Git previews write temporary index contents to the local Git object store. Confirmed snapshots remain under refs/cadence/snapshots. The UI caps Git output at 1 MiB and reviewer patches at 96 KB. Use Terminal for unsupported files or conflicts. Redaction and checks for common secret filenames are incomplete.
- Provider tests use a synthetic process for turns, approvals and usage. The offline startup control uses the real executable. A paid task, authenticated quota reads, remote cloning, real approval restoration and comparative memory measurements remain unverified.
- The [roadmap](PLAN.md) still includes Claude, cross-provider review, project-specific concurrency, additional recovery, context-window warnings and guarded worktree cleanup. This build keeps worktrees and supports review on demand after editing.
