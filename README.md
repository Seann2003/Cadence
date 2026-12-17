# Cadence

A local macOS desktop built with Tauri, React, SQLite, Tabler Core and Tabler Icons. The Graphite layout uses the [XY-Zed](https://github.com/zarifpour/xy-zed) palette by Daniel Zarifpour, with locally bundled IBM Plex Sans and Lilex from [Zed’s font assets](https://github.com/zed-industries/zed/tree/d4b102c50767f554c14c0744eb3b71f249d33d3a/assets/fonts). The [theme license](public/XY-Zed-LICENSE.txt) and [IBM Plex](public/fonts/license.txt) and [Lilex](public/fonts/OFL.txt) licenses ship with the assets.

## Install on macOS

Requires an Apple Silicon Mac (M series) running macOS 13 or later.

1. [Download the latest release](https://github.com/Seann2003/Cadence/releases/latest). Choose the **macOS arm64 DMG** under **Assets**.
2. Open the DMG, drag **Cadence** to **Applications**, then eject the disk image.
3. Open **Cadence** from Applications. This build is ad hoc signed and has no Apple notarization. If macOS says it can’t verify the developer, check the download against the release checksum. If you trust the build, go to **System Settings → Privacy & Security → Open Anyway** and confirm.
4. In **Agent setup**, choose a coding agent and follow its sign-in instructions. For Git and updated Codex or Claude Code verification, install Apple’s Command Line Tools with `xcode-select --install` in Terminal if needed.

To update, choose **Quit when idle** from the Cadence menu bar icon. Wait for Cadence to quit before replacing the app in Applications. Closing the window alone can leave tasks running.

## Try it

On first launch, **Agent setup** groups detected tools and saved logins above other available agents. Detection is local. A saved login can expire. Nothing is downloaded or signed in until you choose it. Select **Continue** to skip any or all setup. Reopen it from the robot icon above the sidebar, including on Macs with existing projects. **Recheck agents** refreshes the list after changes in Terminal.

1. **Add project** opens a local folder, creates an empty folder, or clones from an HTTPS or SSH Git URL or a GitHub owner/repository. Use trusted projects. Local Git filters and project settings can run programs. Cloning uses existing Git credentials and known SSH hosts. Choose a new folder name. A failed clone can leave the folder behind.
2. Git is optional. Cadence never initializes Git or makes an initial commit. Folders without their own `.git` directory or worktree file, and newly initialized repositories without a commit, open as local projects. Tasks work directly in that folder, one at a time. They skip setup, patch review, Apply and cleanup. Back up important files before allowing edits. If you initialize Git and commit on your own, open the repository root again to use worktrees for new tasks. Existing local tasks continue to use the original folder.
3. **⌘P** switches projects. Filter by name or path and use arrows and Return. ⌘1 through ⌘9 select a project directly. ⌥⌘N selects **No project** and leaves running tasks alone. The selected project persists locally. ⌘N creates a task, ⌘K searches titles, paths and transcript words, and ⌘\ toggles the sidebar.
4. In **New chat**, choose Codex, Claude, Cursor or Kimi and use the shield beside the model to set chat permissions. In a Git checkout with a commit, new tasks get a branch and worktree from HEAD. Uncommitted files stay behind. Sending a message starts one builder after confirmation. The selected provider receives project context and charges may apply.
5. **Changes** previews the result on the original checkout’s current branch, including non-ignored new files. Check the patch for secrets. **Ask reviewer** sends that exact patch and an editable goal to a fresh read-only session with the selected provider. Its answer appears in the conversation. Review is optional and cannot approve or apply a change.
6. **Apply locally** rechecks the task and target before fast-forwarding the original checkout to a single-parent commit. A dirty target, conflict or stale patch blocks Apply. Refresh to review new changes. Cadence retains the task branch and integrated snapshot. After Apply it removes only an idle, clean, verified Cadence worktree with the exact integrated commit tree. Dirty, ignored, untracked or uncertain work stays in place. Opening Changes, Terminal or a follow-up can recreate a removed worktree from its retained branch. Opening Changes reconciles an interrupted Apply. Apply never pushes. Keep other Git writers idle during Apply.

## Cursor Agent and Kimi Code

On Apple Silicon, open **Agent setup** in the sidebar. Choose **Set up** beside Cursor or Kimi, review the pinned release and confirm installation while chats are idle. Cadence needs its verified package even if the CLI is already on your PATH. These packages come from Cursor and Moonshot's GitHub releases respectively. Cadence verifies the archive and the entire installed directory. It leaves terminal installations alone. Open the model menu in a new chat and select the provider. Each task keeps its own session.

- **Cursor** uses Agent Client Protocol v1. Cadence prefers an existing Cursor Agent login in macOS Keychain. Otherwise choose **Sign in with Cursor** and finish in your browser, comparing the code if shown. This updates the login shared with Cursor Agent. Signing into the editor alone may be insufficient. Cursor’s plan and usage limits apply. As a fallback when there is no saved login, set `CURSOR_API_KEY` in the environment that launches Cadence. A failed login check never retries with the key. If your project defaults to Supervised, use the shield to choose Read-only or Auto. Auto permits workspace edits without a prompt. Shell processes are blocked. Cursor account privacy settings apply. Cadence cannot verify telemetry suppression. Cursor runs and reviews are blocked on tasks with spending or token limits because this integration cannot measure their usage.
- **Kimi** uses Wire 1.10. Use the Terminal command in **Agent setup** or run `kimi login` to populate managed Kimi Code models and OAuth credentials in `~/.kimi`. Cadence connects to the Kimi Code endpoint with telemetry disabled. It offers directory listing and text reads, with whole-file writes in Supervised and Auto. Supervised asks once per edit. Reads are limited to 100 KB and write previews to 32 KiB. The parent directory must exist. Reviews use no tools. Wire reports step tokens and supports steering.

Both integrations support streaming, cancellation and independent review. Neither offers Full access, managed subagents, account windows, external session import or generated titles and summaries. Provider history is stored separately from the Cadence transcript. See the [harness contract and checks](PROVIDERS.md).

## Engineering modes and checks

Quick sends the request verbatim. In other modes, enabling helpers adds a short instruction to divide independent work and verify the combined result. The prompt stays editable. Short action requests such as “Fix login retries” keep their local chat title and skip a separate title request. See the [agent communication guide](CLAUDE.md) and [offline performance measurements](qa/agent-performance.md).

Use the mode in the composer footer with any provider. **Build** is the default for changes. Short questions can start in **Quick**, which sends just your text. **Thorough** asks for invariants, counterexamples and failure paths. **Debug** asks for a reproduction and regression test. **Optimize** asks for comparable measurements and a correctness check. An explicit choice sticks to this task on this Mac. It leaves the model, permissions, effort and helper settings alone.

At confirmation, expand **Edit criteria and project context** to change the definition of done, constraints and paths. You can also edit the final prompt directly. Cadence builds it locally without a model call. Native provider instructions still apply. **Project guide** beside the mode picker saves notes and a suggested check command locally for this project. Prefix a line with `[apps/web]` to include it only for a selected package in that directory or below. Git tasks offer up to 150 tracked manifest names. Discovery reads names only. Direct folders can use notes and manually entered paths.

For an isolated Git task, open **Changes → Run checks**. Review the complete patch and command, including any scripts and dependencies it can run. Approve once. Cadence exports the proposed merged tree into a temporary directory without Git metadata or ignored dependencies. Include setup in your command if needed. Bash runs with error and pipeline failure checks, temporary HOME and TMPDIR, CI=true and a fixed system and Homebrew PATH. Stop cancels a check. The shell has a five-minute limit.

**This is not a security sandbox.** Scripts have your account's filesystem and network access. Only use trusted code. The command and a small filtered output excerpt are stored locally. Redaction is best effort. Avoid secrets. Checks consume a local slot without launching an AI or changing its permissions.

Open **Review changes** and expand the receipt to inspect the command, elapsed time and result. A pass means the command succeeded. Some common zero-test outputs are flagged inconclusive. Inspect actual coverage, especially for skipped tests. Results belong to the displayed patch and command. Refresh after edits. Cadence rechecks the patch identity before applying. A review or completed turn alone does not certify a change.

**Fix failed checks** offers one editable, potentially billable repair per failed receipt. Review the quoted diagnostic before sending. Normal trust and spend limits apply. Open **Recheck repair** on the new patch to confirm the command again. **Ask reviewer** sends the displayed goal and patch to a separate read-only session. Check diagnostics stay local unless included in a prompt you send.

**Task usage** shows the last ten completed runs on this Mac, including failures and stops. Timings start at admission and include queueing. First activity measures a displayable answer fragment, activity event or completed reply at the supervisor. Rendering and network delays can differ. Live previews show only the lead's public text, coalesced and capped at 32 KiB per message. Only complete messages enter history. Clearing the conversation removes its checks and timing history. Project guide settings remain until edited.

## Steering and task messages

While a Claude, Codex or Kimi builder is running, type in the composer and choose **Steer** or press Return. Review the update and confirm. **Stop** remains available. Codex targets the active turn. Claude can take the update between tool calls or continue in a follow-up turn in the same session. Additional usage may incur charges. Wait for one update to be acknowledged before sending another.

Open **Task messages** in the header to send a one-time update to another task in the same project. **Share final replies with this task** is off by default. Enable it separately for each destination and direction. It shares the lead builder’s final reply on success, excluding review messages, activity logs and intermediate replies. Updates can cross providers. Share only trusted material. Automatic sharing skips replies over 16 KB or containing recognizable credentials.

Both conversations keep an expandable copy. A running recipient can receive the update as reference material under its existing permissions. Idle tasks, independent reviewers, tasks awaiting approval, tasks at a limit and tasks bypassing permissions receive local copies only. **Use in draft** adds a copy for editing before you send. Clearing a conversation or changing its provider removes its links. Copies already sent to other tasks remain there.

**Provider accepted** confirms acknowledgment. The model may still be processing the update. If a run ends without acknowledgment, Cadence shows **Delivery unconfirmed** and never retries automatically. **Context compacted** marks a provider-reported compaction of the lead conversation. Local history stays intact.

## Sidebar and CLI sessions

**All** groups tasks from all providers by project, including linked Git worktrees. Select the funnel or switch projects with ⌘P to focus on one project. **Needs you** shows approvals and interruptions across projects. Expand a project to see the first four tasks plus active, selected, unread and blocked tasks. A teal dot marks a reply until the latest messages are displayed in a focused window. Use **Show more** for older history.

**CLI sessions → Show CLI sessions** turns on local discovery. It starts off. The sidebar checks up to 500 recent entries per provider on launch, focus, project changes or manual refresh. Codex uses the local `state_5.sqlite` index under `CODEX_HOME` or `~/.codex` for CLI and editor sessions. Claude Code uses bounded excerpts from top-level session files under `~/.claude/projects`. Titles can contain prompt text. Search includes these titles and paths. Missing, malformed or unsupported records can be skipped. CLI history does not report live status.

Choose an entry, check the folder and select **Resume in Cadence** to register the project and link a task. A CLI session started in a subfolder stays scoped to that folder. Git tasks start from the current commit in the original checkout. Local tasks use the original folder directly. On your first confirmed message the same provider forks the conversation, leaving the original session untouched. Earlier messages stay in the CLI. Claude access, task permissions and spending controls still apply. Turning off discovery hides the external list and keeps linked tasks. Clearing a task's history drops its link, so the original can appear again on refresh.

## Git and GitHub

Use the branch, **Commit & push** and **Changes** controls at the bottom of the sidebar. The current task has a separate worktree. Choose **Project checkout** to work in the original folder. Switch, create or track branches only from a clean project checkout. **Fetch origin** updates cached remote branches. Sidebar counts compare tracked changes against the merge base with the cached origin branch, falling back to the default branch or HEAD. Open the preview to include new files.

Review the patch and commit message before confirming. Commits include all changes and non-ignored new files. Mixed staging, conflicts, binary changes, some private files and stale previews can block the operation. Git hooks are disabled. Check earlier commits for secrets before pushing. Push uses the existing Git credentials, targets the same branch on a matching GitHub origin and never forces. If a push fails, check the local commit and refresh before retrying.

The **GitHub** icon opens pull requests, issues and Actions inside Cadence. Set a github.com HTTPS or SSH origin and sign in once with `gh auth login`. Cadence calls the installed GitHub CLI from a temporary directory. GitHub receives API requests when you open its tabs. GitHub writes show a confirmation and use your account permissions. If a request times out, refresh before retrying.

- Browse open or closed pull requests, inspect file patches, checks and reviews, create drafts or ready pull requests from pushed branches, comment, review, close, reopen or merge. Reviews and merges specify the displayed head commit.
- Browse, create, edit, comment on, close and reopen issues.
- Check workflow runs and jobs, cancel runs or rerun all or failed jobs.

### Workspace pull requests and issues

Open a Git checkout with **Add project → Local folder**. A plain parent folder containing repositories has no Git controls. Open the specific checkout to use its inbox. Use **Pull requests** or **Issues** above the sidebar Git controls. Each button shows the workspace’s open count after the first inbox visit. The list groups results by GitHub repository. A single Git repository has one shared set of PRs and issues across its packages.

- Cadence scans the selected folder for GitHub origins in the root, nested checkouts and initialized submodules. It counts each origin once. It skips symlinks, hidden directories, common dependency and build folders, and child checkouts whose Git metadata points outside the workspace. A warning appears if a scan reaches 100 Git checkouts, 12,000 directories or 250,000 entries.
- Opening either inbox queries GitHub using the signed-in CLI. Cadence caches results in window memory and refreshes open counts every five minutes while that workspace is selected and the window is visible. Use **Refresh workspace** after adding or moving repositories. Failed requests are marked so you can distinguish cached data from current results.
- Use **Open** or **Closed**, filter by repository, author, assignment or direct review request, or search by number and title. Counts cover the full result. Filters and search apply to loaded rows, with **Load more** for additional pages of 50. **Unread in Cadence** tracks unopened or updated items for this window independently of GitHub notifications.
- Open an item for the same native detail view and actions as the repository panel. **New agent task** adds that checkout as a project when you confirm creation. Choose a provider and review the draft link before sending. The worktree starts at the checkout’s current commit. Cadence leaves the PR branch untouched and never starts a provider automatically.

## Project settings

Open **Project settings** from the sidebar to manage Claude access and, in Git projects, cross-provider review. Expand **Advanced** to choose **Supervised** or **Read-only** as the default. Git projects also have an optional setup command and a parallel agent limit here. They use the global limit unless you set a project limit. In the composer, choose **Use project default** to follow changes to that setting, or choose a specific mode for the current chat. Read-only blocks agent edits. Supervised Codex can write within its workspace and request escalations. Supervised Claude has read and search tools, asks before each file edit and has no shell. Reviewers run separately from builders. The Claude reviewer has no tools.

Use the shield beside the model picker to change permissions for an idle task. **Auto** allows Codex to run sandboxed commands and write in the workspace with escalations denied. Claude Auto allows validated workspace edits without a prompt and keeps shell commands disabled. **Full access** (dangerously skip permissions) requires explicit confirmation for that chat. It allows shell commands, network access and changes outside the workspace without approval. The selection persists across turns. Reviews stay read-only. Separately approved setup commands still run.

For Auto and read-only Codex tasks and reviews, Cadence disables hooks, plugins, apps and configured MCP servers. It checks the thread’s server status before sending a prompt. Supervised Codex retains configured extensions. Helpers can write files outside the model’s sandbox, so use supervised mode only with trusted extensions.

Grant Claude access separately per folder or repository. Git access includes Cadence worktrees at different revisions. Revoking access blocks new turns and resumes. Stop any active turn separately. Repository identity changes invalidate prior permission. Once a builder has a saved session, changing providers requires a new task.

Open the model menu in the message bar to search the signed-in CLI’s catalog. Click a model and choose a supported reasoning level. Star favorites locally or use ⌘1 through ⌘9 while the picker is open. Fast can consume more credits. Cadence saves the choice for this task. The paperclip inserts a relative file reference.

**Record prompt** starts on-device Apple speech recognition in the packaged Mac app. Grant Microphone and Speech Recognition access when prompted. Stop to insert the transcript at the current selection, or discard with ×. Switching chats cancels the recording. Each recording lasts up to 60 seconds. The audio stays on this Mac. Text is saved as a normal editable draft and never sent automatically. If your language or device is unavailable, the fallback uses macOS Dictation with your system settings.

**Code progress** opens a drawer from the sidebar. It refreshes every two seconds during a run. Select a file to see its changes since the task’s base commit, including uncommitted work and new files. Local folders show readable files modified since the latest turn began, including edits by other applications. Hidden, generated and nested project folders may be skipped. The view is limited to 500 entries, 12,000 scanned entries in local folders, 256 KB per new or local file and 1 MiB per Git patch. Closing the drawer stops refreshes.

By default, reviews use the builder’s provider in a fresh session. Enable **Cross-provider review** in the Git project’s settings to choose a different provider when confirming a review. That provider receives the displayed patch and goal, uses its own defaults and may charge separately. The builder keeps its original session. Claude access is still required for any Claude review.

An optional, explicitly approved shell command runs before the first builder turn in each newly created or restored worktree, including read-only tasks. Setup uses /bin/sh with temporary HOME and TMPDIR and a fixed PATH including Homebrew. Scripts can change across revisions, use the network and access your files. The command is stored locally. Keep secrets out of it. A failure or five-minute timeout preserves the files. **Retry setup** runs only the command.

## Agent activity

Open **Activity** in the task header after the provider starts. When helpers join, the button shows the total agent count, including the lead. Expand a row to see its model, recent actions and any reported result. The panel updates while open. Press Escape to close it.

For Claude or Codex, check **Allow subagents** when confirming a builder message and ask the model to delegate. This starts unchecked for each turn. Choose a maximum of 1–8 distinct helpers and a shared turn token limit. The defaults are two helpers and 100,000 tokens. For example, ask it to have one agent inspect the parser and another check its tests. Opening the panel never launches an agent. Helpers share the task’s workspace and slot and can consume extra tokens.

The turn token limit includes the lead and reported helper usage. **Task usage** also lets you set a dollar limit using your fallback rate. On delegated turns Cadence stops the whole run when reported usage reaches the turn or task limit, or when the estimated task spend reaches its limit. Codex also gets a native concurrency cap. Cadence checks both providers’ helper counts as new agents appear. Reports can arrive after work starts, and interrupted turns may lack usage data. These limits cannot guarantee a bill.

In supervised Codex tasks, a supported command approval from a helper shows the helper’s name. Allow or deny each request once. Unknown threads, stale turns and unsupported requests remain blocked.

Cadence keeps the current or most recent turn locally, with up to 20 recent actions per agent. Starting another turn or clearing local history clears the report. Details depend on what the provider reports. **Tracking ended** means the task ended without a final status for that helper. The activity view omits raw tool inputs, command output and private reasoning. Names, progress messages and result excerpts can contain project information. Common credential patterns are redacted.

## Usage and supervision

- Hover over or focus **Used** at the bottom of the sidebar. Click to pin it. Escape closes it. Switch between used and remaining percentages. The gauge is the selected task and the provider icon represents the tightest reported window for that provider. A dash indicates missing data.
- Hover reads local data. Refresh requests the selected provider’s account windows from an empty temporary folder without sending a model prompt. Claude skips the local transcript scan. Windows depend on provider support and expire at the reported reset time.
- Open **Task tokens** in the card to adjust limits. Dismissible warnings appear at 90% of a task token limit, a reported account window or the builder’s reported context window. These measure different things. Reviews count toward the task total and leave the builder’s context unchanged.
- **Estimated cost** combines reported per-turn API costs with an optional fallback USD rate per million unpriced tokens. The rate also applies to earlier unpriced usage. Subscription billing can differ. A spending limit requires a fallback rate. Token and spending limits pause new turns and reviews. An active turn can overshoot.
- Click the slot and queue counts to set a global limit from 1 to 10 while idle. The default is two. Git projects can set a lower limit in project settings. Approvals and detached agents count against both limits. Uncertain launches and surviving helpers also hold a slot until recovery confirms exit. A failed workspace preparation without process evidence uses no slot. Queued tasks start in submission order as their project and global limits allow.
- **Needs you** lists decisions and interruptions across projects. Click the folder or branch below the composer to open that workspace in Terminal. Long conversations load in pages of up to 60 messages.
- Open **Provider and privacy** from the info button beside **Account usage**. You can clear the selected chat’s local history there after confirmation. The panel samples established TCP peers for verified task provider processes every four seconds while open. It saves no connection history. Helpers, UDP and short connections can be missed. An address alone cannot establish direction or purpose.

Closing the window during a run keeps the supervisor in the menu bar. On launch and every 30 seconds, Cadence checks uncertain process groups against the macOS boot session and process identity. **Detached** and **Check workspace** block duplicate launches. Use **Recheck** to check sooner. For a **Detached** task, **Force stop** asks for confirmation and checks the run, boot session, user, process group and leader start time again before stopping the group. Partial changes remain. The workspace stays reserved until exit is confirmed. **Check workspace** has no force-stop action because ownership is uncertain. **Interrupted** allows an explicit resume when a session exists. No prompts replay automatically. If a session has expired, the files remain available. Clearing local history discards the session link.

## Build and test

Use the macOS command line tools, Node 22.22 or later, npm, Python 3 and Rust 1.90 or later.

```sh
npm ci
npm test
npm run package
codesign --verify --strict --deep src-tauri/target/release/bundle/macos/Cadence.app
```

Use `npm run desktop` for local development. Close the packaged app first. Both share a single-instance lock and data under `~/Library/Application Support/local.cadence.desktop`. The SQLite file and task trees are kept there. Clearing a conversation retains Git work and provider-side history. Storage relies on OS permissions. Redaction catches common credential patterns only. Keep secrets out of prompts.

For optional UI checks in Codex, run `npx impeccable@4.13.16 install --project --providers=codex` from the repository root. Reload Codex and review the project hooks in `/hooks`. The checks run after edits and at the end of a turn when the skill is installed and the hooks are trusted. The skill and local consent stay on your machine.

## Safety and limits of this build

- Cadence has no analytics, automatic self-updater or remote UI assets. The provider can send project context outside the machine. A worktree is not a security sandbox. Approving a command can grant access beyond the worktree.
- **Agent updates** (download icon above the sidebar) checks the official npm registry for Codex and Claude Code on Apple Silicon. Select agents, review the versions and confirm while chats are idle. Cadence downloads only when asked and installs a private copy of each verified CLI in its app data folder under `agents`. This takes precedence over the terminal installation. A failed update leaves the existing executable in place.
- Cadence checks Codex and Claude Code independently at startup. The original Apple Silicon builds of Codex 0.177.4 and Claude Code 2.1.346 have pinned SHA-256 digests. Updated executables must pass a vendor signature check and [offline provider controls](qa/provider-updates.md). These checks use synthetic data and require macOS Command Line Tools. They cover specific telemetry and permission settings. Managed policy and other network traffic can still apply.
- A changed executable detected before launch blocks the request and triggers another check. Retry after verification. To refresh installations manually, open **Provider and privacy → Recheck providers**. Sign in separately through each CLI.
- The automated suite covers isolated worktrees, local folder safety, database migration and rollback, transcript deletion, stale and conflicting integrations, follow-up commits, interrupted Apply, usage windows and approval isolation. The optional [desktop smoke test](qa/desktop.cjs) exercises the compiled UI with synthetic Tauri responses. Run it with Node after building, with Playwright on the module path and Chrome installed.
- Git previews write temporary index contents to the local Git object store. Confirmed snapshots remain under refs/cadence/snapshots. The UI caps Git output at 1 MiB and reviewer patches at 96 KB. Use Terminal for unsupported files or conflicts. Redaction and checks for common secret filenames are incomplete.
- Signed-in checks returned a Codex usage window, [Claude five-hour and seven-day windows](qa/claude-usage.md) and model catalogs for both providers. Both completed [live two-turn conversations](qa/live-turns.md) through the Rust supervisor. The [independent review evaluation](qa/verifier-eval.md) used six synthetic patches. Repeating these live checks can incur charges.
- The [delegation checks](qa/live-turns.md#delegated-turns) cover completion, cancellation and reported limits on both providers. The [ten-task stress test](qa/stress.md) and [native window and tray test](qa/lifecycle.md) use synthetic providers. [HTTPS clone checks](qa/clone.md) cover public GitHub and a local fixture. The [Dictation check](qa/dictation.md) covers the macOS responder, draft and shortcut fallback. Live microphone transcription remains unverified. The [memory checks](qa/memory.md) cover local sampling, 100 task switches, long conversations and ten stop cycles. macOS Keychain prompts interrupted the matched T3 comparison, so it remains inconclusive.
