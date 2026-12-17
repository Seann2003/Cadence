const { chromium } = require("playwright"),
  assert = require("node:assert/strict");
(async () => {
  const b = await chromium.launch({
    executablePath:
      "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    headless: true,
  });
  try {
    const p = await b.newPage({ viewport: { width: 1040, height: 700 } });
    p.setDefaultTimeout(4000);
    const errors = [];
    p.on("pageerror", (e) => errors.push(e.message));
    await p.route("**/*", (r) => {
      const path = "dist" + new URL(r.request().url()).pathname;
      r.fulfill({ path: path === "dist/" ? "dist/index.html" : path });
    });
    await p.addInitScript(() => {
      let state = {
        selected: null,
        concurrency: 3,
        slots: { used: 0, detached: 0, uncertain: 0 },
        checking: false,
        quotas: [],
        tasks: [],
        projects: [],
        git_projects: [],
        approvals: {},
        provider: "0.177.4",
        claude: "2.1.346",
        policies: {},
      };
      let enabled = false;
      const sessions = ["codex", "claude"].map((provider, i) => ({
        id: "external-" + provider,
        title: "Continue " + provider + " plan",
        provider,
        cwd: "/tmp/Atlas-wt",
        repo: "/tmp/Atlas-wt",
        group: "/tmp/Atlas",
        branch: "feature/sidebar",
        updated: 1723456789 + i,
        stamp: "folder",
        local: false,
      }));
      window.__TAURI_INTERNALS__ = {
        transformCallback: (cb) => {
          window.onChange ??= cb;
          return 0;
        },
        invoke: async (cmd, body) => {
          const t = state.tasks[0];
          switch (cmd) {
            case "sidebar":
              enabled = body.enabled ?? enabled;
              return {
                enabled,
                groups: { "/tmp/Atlas-wt": "/tmp/Atlas" },
                sessions: enabled ? structuredClone(sessions) : [],
                warnings: [],
              };
            case "resume_session": {
              const row = body.session;
              window.resumed = row;
              sessions.splice(
                sessions.findIndex((s) => s.id === row.id),
                1,
              );
              state.projects.unshift(row.repo);
              state.git_projects.push(row.repo);
              state.tasks.unshift({
                ...t,
                repo: row.repo,
                id: "imported",
                provider: row.provider,
                title: row.title,
                status: "Ready",
                local: false,
                has_thread: true,
                last_message_id: null,
                draft: "",
              });
              return "imported";
            }
            case "mark_read":
              state.tasks.find((t) => t.id === body.id).unread = false;
              window.readTask = body.id;
              return;
            case "agent_setup":
              if (location.search === "?empty")
                return ["codex", "claude", "cursor", "kimi"].map((id) => ({
                  id,
                  account: "missing",
                }));
              return [
                {
                  id: "codex",
                  account: "login",
                  loginCommand: "'/tmp/codex' login",
                },
                { id: "claude", account: "login" },
                {
                  id: "cursor",
                  account: window.signedIn ? "login" : "missing",
                  browser: true,
                },
                {
                  id: "kimi",
                  terminal: true,
                  account: "needsModels",
                  loginCommand: "'/tmp/kimi' login",
                },
              ];
            case "sign_in_agent":
              if (body.provider !== "cursor" || !window.cursorInstalled)
                throw "Unexpected sign-in";
              body.channel.onmessage("123 456");
              return new Promise((resolve, reject) => {
                window.completeLogin = () => {
                  window.signedIn = true;
                  resolve();
                };
                window.stopLogin = () => reject("Sign-in cancelled.");
              });
            case "cancel_agent_login":
              window.stopLogin();
              return;
            case "agent_release":
              (window.releaseChecks ??= []).push(body.provider);
              return body.provider === "cursor"
                ? "2026.12.15-99da7c2"
                : body.provider === "codex"
                  ? "0.178.0"
                  : "2.1.351";
            case "update_agent":
              if (!body.confirmed) throw "No confirmation";
              (window.updated ??= []).push(body.provider);
              if (body.provider === "cursor") {
                window.cursorInstalled = true;
                return;
              }
              if (body.provider === "claude") throw "Signature check failed";
              state.provider = body.release;
              return;
            case "code_progress":
              if (body.id !== t.id) throw "Wrong task";
              window.progressReads = (window.progressReads ?? 0) + 1;
              return {
                files: [
                  {
                    path: "src/retry.ts",
                    added: 1,
                    removed: 1,
                    kind: "Changed",
                  },
                  {
                    path: "src/test.ts",
                    added: null,
                    removed: null,
                    kind: "New",
                  },
                ],
                selected: body.file || "src/retry.ts",
                patch:
                  body.file === "src/test.ts"
                    ? "+expect(retry).toPass()"
                    : "@@ -1 +1 @@\n-const limit = 1;\n+const limit = 3;",
              };
            case "record_prompt":
              window.mic = body.channel;
              if (window.micDenied) throw "Microphone disabled";
              body.channel.onmessage({
                phase: "recording",
                text: "Testing voice",
              });
              return;
            case "finish_prompt":
              if (body.discard) window.discards = (window.discards ?? 0) + 1;
              window.mic.onmessage({ phase: "done", text: "Spoken prompt" });
              return;
            case "verify_providers":
              window.providerCheck = true;
              state.provider = "0.177.5";
              state.claude = null;
              state.claude_error = "Claude failed the offline privacy check.";
              return;
            case "connections":
              return {
                inspected: 1,
                skipped: 0,
                peers: [["codex", "192.0.2.1:443"]],
              };
            case "list_models":
              if (["cursor", "kimi"].includes(body.provider))
                return [
                  {
                    id: body.provider + "-test",
                    label: body.provider + " test model",
                    efforts: [],
                    default_effort: null,
                    fast: false,
                    preferred: true,
                  },
                ];
              return body.provider === "claude"
                ? [
                    {
                      id: "sonnet",
                      label: "Sonnet",
                      efforts: ["low", "medium", "high"],
                      default_effort: null,
                      fast: false,
                      preferred: true,
                    },
                  ]
                : [
                    "6.3-Astra",
                    "6.2-Astra",
                    "6.2-Sol",
                    "6.1 Terra",
                    "6.1-Sol",
                    "6-Astra",
                    "6-Sol",
                    "6-Luna",
                    "5.6-Luna",
                  ].map((name, i) => ({
                    id: "gpt-" + name.toLowerCase().replace(" ", "-"),
                    label: "GPT-" + name,
                    preferred: i === 0,
                    fast: true,
                    default_effort: "medium",
                    efforts: [
                      "low",
                      "medium",
                      "high",
                      "xhigh",
                      "max",
                      "ultra",
                      "persistent",
                    ],
                  }));
            case "summarize_task":
              window.summarized = body.id;
              return "- Added **retries** to the client";
            case "rename_task":
              t.title = body.title;
              return;
            case "set_limit":
              t.budget = body.budget;
              return;
            case "choose_model":
              window.choice = body.choice;
              Object.assign(t, body.choice);
              return;
            case "reference_file":
              return "src/retry.ts";
            case "dictate": {
              const el = document.activeElement;
              (window.dictationCalls ??= []).push([
                el.tagName,
                el.selectionStart,
                el.selectionEnd,
                el.value,
              ]);
              if (window.dictationCalls.length === 1)
                throw "Use the macOS Dictation shortcut.";
              return;
            }
            case "force_stop":
              if (body.run !== t.detached_run || t.id !== body.id)
                throw Error("Wrong run");
              t.status = "Interrupted";
              t.detached_run = null;
              return;
            case "snapshot": {
              window.detach = () => {
                t.status = "Detached";
                t.detached_run = "stale-run";
                window.onChange({ event: "changed" });
              };
              if (window.long) state.tasks[0].last_message_id = 161;
              const snapshot = structuredClone(state);
              snapshot.providers = ["codex", "claude", "cursor", "kimi"].map(
                (id) => ({
                  id,
                  name: id[0].toUpperCase() + id.slice(1),
                  version: {
                    codex: state.provider,
                    claude: state.claude,
                    cursor: "2026.12.15-99da7c2",
                    kimi: "1.52.0",
                  }[id],
                  error: id === "claude" ? state.claude_error : null,
                  modes:
                    id === "cursor"
                      ? ["read-only", "auto"]
                      : id === "kimi"
                        ? ["read-only", "supervised", "auto"]
                        : ["read-only", "supervised", "auto", "dangerous"],
                  fileApprovals: ["kimi", "claude"].includes(id),
                  needsGrant: id === "claude",
                  metered: id !== "cursor",
                  helpers: ["codex", "claude"].includes(id),
                  summaries: ["codex", "claude"].includes(id),
                  quota: ["codex", "claude"].includes(id),
                  notice: "Local exporter check passed for this executable.",
                }),
              );
              if (location.search) {
                for (const h of snapshot.providers) {
                  if (
                    location.search === "?empty" ||
                    (h.id === "cursor" && !window.cursorInstalled) ||
                    h.id === "kimi"
                  ) {
                    h.version = null;
                    h.error = "Install " + h.name + " in Agent updates.";
                  }
                }
              }
              if (window.checkoutMissing) {
                snapshot.git_projects = [];
                for (const task of snapshot.tasks) task.branch = null;
              }
              return snapshot;
            }
            case "add_project": {
              let path = "/tmp/" + (body.name || "Atlas");
              if (body.source !== "new") state.git_projects.push(path);
              state.projects.unshift(path);
              return { path };
            }
            case "select_project":
              state.selected = body.repo;
              return;
            case "set_concurrency":
              state.concurrency = body.limit;
              return;
            case "project_guide":
              if (body.guide) window.guide = body.guide;
              return {
                guide: window.guide ?? { notes: "", recipe: "" },
                packages: ["apps/web/package.json", "api/go.mod"],
              };
            case "task_evidence":
              return {
                goal: window.sent,
                last: window.check,
                timing: [
                  {
                    id: "a",
                    kind: "Codex",
                    status: "Finished",
                    elapsed: {
                      queue_ms: 4,
                      ready_ms: 15,
                      first_ms: 90,
                      total_ms: 321,
                    },
                  },
                ],
              };
            case "changes":
              return {
                key: "f".repeat(64),
                target: "main",
                tip: "21346bce",
                patch:
                  "diff --git a/retry.ts b/retry.ts\n@@ -1 +1 @@\n- retry(1)\n+ retry(3)",
                result: "tree",
              };
            case "search_messages":
              return state.tasks
                .filter((task) => task.status === "Finished")
                .map((task) => task.id);
            case "apply_changes":
              window.applied = body;
              return;
            case "project_policy":
              return (
                state.policies[body.repo] ?? {
                  identity: "local",
                  mode: "supervised",
                  setup: "",
                  claude_trusted: false,
                }
              );
            case "save_policy":
              state.policies[body.repo] = body.settings;
              window.savedPolicy = body;
              return;
            case "workspace_repositories":
              window.scans = (window.scans ?? 0) + 1;
              return {
                repos: ["api", "web"].map((n) => ({
                  repo: body.root + "/" + n,
                  origin: "team/" + n,
                })),
                warnings: [],
              };
            case "github_task":
              window.handoff = body;
              state.projects.push(body.task.repo);
              state.git_projects.push(body.task.repo);
              state.tasks.unshift({
                ...t,
                ...body.task,
                status: "Ready",
                local: false,
                branch: "cadence/test",
                draft:
                  "Review https://github.com/" +
                  body.origin +
                  "/pull/" +
                  body.number,
                last_message_id: null,
                has_thread: false,
              });
              return body.task.id;
            case "git_panel": {
              const { operation: op, target } = body;
              const remote = {
                origin: "demo/Atlas",
                branch: target.id ? "cadence/retry" : "main",
              };
              if (op.kind === "remote") return remote;
              if (op.kind === "publish" || op.kind === "switch") {
                window.gitWrite = body;
                return { notice: "Git operation succeeded" };
              }
              return {
                ...remote,
                head: "c".repeat(40),
                base: "origin/main",
                added: 2,
                removed: 1,
                new_files: 1,
                branches: ["main", "fix"],
                remotes: ["main", "topic"],
                ahead: 1,
                dirty: !!target.id,
                pushable: true,
                key: "snapshot",
                diff: "+overall",
                changes: "@@ -1 +1,2 @@\n-old\n+updated\n+retry",
                commits: "cafe Retry",
                blocked: null,
              };
            }
            case "github_request": {
              const request = body.request;
              const row = {
                id: 15,
                number: 7,
                user: { login: "tester" },
                title: "Fix retries",
                state: "open",
                head: { sha: "a".repeat(40), ref: "fix" },
                base: { ref: "main" },
                updated_at: "2026-12-17",
                name: "CI",
                display_title: "Check retries",
                head_branch: "fix",
                status: "completed",
                conclusion: "failure",
              };
              switch (request.kind) {
                case "inbox": {
                  const web = body.origin === "team/web";
                  if (web && window.failWeb) throw Error("Web access revoked");
                  const user = { login: web ? "mila" : "dev" };
                  const item = {
                    number: request.after ? 6 : 7,
                    title: request.after
                      ? "Older change"
                      : request.closed
                        ? "Archived change"
                        : web
                          ? "Improve keyboard navigation"
                          : "Handle retry timeouts",
                    state: request.closed ? "MERGED" : "OPEN",
                    author: user,
                    updatedAt: "2026-12-17",
                    assignees: { nodes: [user] },
                    reviewRequests: {
                      nodes: [
                        { requestedReviewer: { login: web ? "dev" : "mila" } },
                      ],
                    },
                    mergeable: web ? "CONFLICTING" : "MERGEABLE",
                    reviewDecision: web ? "REVIEW_REQUIRED" : "APPROVED",
                    commits: {
                      nodes: [
                        {
                          commit: {
                            statusCheckRollup: {
                              state: web ? "FAILURE" : "SUCCESS",
                            },
                          },
                        },
                      ],
                    },
                  };
                  return {
                    viewer: { login: "dev" },
                    repository: {
                      pullRequests: {
                        nodes: [item],
                        totalCount: web ? 1 : 2,
                        pageInfo: {
                          hasNextPage: !web && !request.after,
                          endCursor: "older",
                        },
                      },
                      issues: {
                        nodes: [
                          {
                            number: 9,
                            title: web
                              ? "Fix keyboard shortcut"
                              : "Report timeout",
                            author: user,
                            updatedAt: item.updatedAt,
                            state: "OPEN",
                            assignees: item.assignees,
                          },
                        ],
                        totalCount: 1,
                        pageInfo: { hasNextPage: false },
                      },
                    },
                  };
                }
                case "repository":
                  return { default_branch: "main" };
                case "branches":
                  return [{ name: "main" }, { name: "fix" }];
                case "inline":
                  return [
                    {
                      id: 4,
                      user: { login: "reader" },
                      body: "Check timeout",
                      path: "retry.ts",
                      line: 12,
                    },
                  ];
                case "pulls":
                case "issues":
                  return [row];
                case "issue":
                case "pull":
                case "run":
                  return row;
                case "comments":
                case "reviews":
                  return [];
                case "files":
                  return [
                    {
                      filename: "retry.ts",
                      patch: "+retry",
                      additions: 1,
                      deletions: 0,
                    },
                  ];
                case "checks":
                  return {
                    check_runs: [{ name: "Build", conclusion: "success" }],
                  };
                case "runs":
                  if ("closed" in request) throw Error("Invalid run query");
                  return { workflow_runs: [row] };
                case "jobs":
                  return { jobs: [{ name: "Test", conclusion: "failure" }] };
                default:
                  window.githubWrite = request;
                  return null;
              }
            }
            case "task_mode":
              window.modeChange = body;
              t.mode_override = body.mode;
              t.mode =
                body.mode ?? state.policies[t.repo]?.mode ?? "supervised";
              return;
            case "create_task":
              body = body.task;
              state.tasks.unshift({
                ...body,
                local: !state.git_projects.includes(body.repo),
                status: "Ready",
                setup_pending: state.git_projects.includes(body.repo),
                mode_override: body.mode,
                mode:
                  body.mode ?? state.policies[body.repo]?.mode ?? "supervised",
                branch: !state.git_projects.includes(body.repo)
                  ? null
                  : "cadence/" + body.id,
                base: "b63094fd",
                tokens: null,
                last_message_id: null,
                draft: "",
              });
              return body.id;
            case "link_task":
              state.links = body.enabled
                ? [[body.address.source, body.address.target]]
                : [];
              return;
            case "send_update":
              window.updateSent = body;
              if (body.address.source !== body.address.target) return;
              state.tasks.find(
                (row) => row.id === body.address.target,
              ).last_message_id = 9;
              return;
            case "history":
              if (state.steering?.[body.id])
                return [
                  ...(window.updateSent?.address.source === body.id
                    ? [
                        {
                          role: "steer",
                          id: 9,
                          body: window.updateSent.body,
                          delivery: "accepted",
                        },
                      ]
                    : []),
                  {
                    role: "incoming",
                    id: 6,
                    peer: "Codex · Retry failed requests",
                    body: "Packaging and signature verification are complete. All checks passed on the new build.",
                    delivery: "local",
                  },
                  { role: "compaction", id: 5, body: "Context compacted" },
                  { role: "activity", id: 4, body: "Command · completed" },
                  {
                    role: "incoming",
                    id: 3,
                    peer: "Claude · Add loading states",
                    body: "I finished the first round of tests.",
                    delivery: "accepted",
                  },
                ];

              if (window.long)
                return Array.from(
                  { length: Math.min(61, (body.before ?? 162) - 1) },
                  (_, i) => ({
                    role: "user",
                    id: (body.before ?? 162) - 1 - i,
                    body: "Long message " + ((body.before ?? 162) - 1 - i),
                  }),
                );
              window.historyReads = (window.historyReads ?? 0) + 1;
              if (t.status === "Finished")
                return [
                  [
                    "user",
                    "Add exponential backoff for server errors. Limit it to three retries and test the edge cases.",
                  ],
                  ["activity", "Command · completed · exit 0 · 18 ms"],
                  ["activity", "Command · completed · exit 0 · 117 ms"],
                  [
                    "activity",
                    "File update · completed  retry.ts, retry.test.ts",
                  ],
                  ["activity", "Command · completed · exit 0 · 1800 ms"],
                  [
                    "assistant",
                    "Requests now retry up to **three times** after a server error. The delay starts at 250 ms and doubles on each attempt. Client errors still fail immediately.\n\n**12 tests passed** in `retry.test.ts`, including the retry cap and the 400 response case.",
                  ],
                ]
                  .map(([role, body], i) => ({ id: i + 1, role, body }))
                  .reverse();
              return state.approvals[body.id]
                ? [
                    {
                      id: 2,
                      role: "assistant",
                      body: "I need permission to rebuild the local fixture.",
                    },
                    {
                      id: 1,
                      role: "user",
                      body: "Please check local indexes.",
                    },
                  ]
                : [];
            case "agent_activity": {
              const task = state.tasks.find((r) => r.id === body.id);
              const done = task.agent_revision > 1;
              return {
                provider: task.provider === "claude" ? "Claude" : "Codex",
                agents: [
                  {
                    name: "Lead",
                    model: "lead",
                    events: ["Waiting for subagents"],
                    status: "Running",
                  },
                  {
                    name: "Check retry policy",
                    model: "test-model",
                    events: ["Read · retry.ts", "Checking timeout handling"],
                    status: done ? "Completed" : "Running",
                    result: done ? "Retries stop after three attempts." : "",
                  },
                  {
                    name: "Run regression tests",
                    model: "",
                    events: ["Command failed"],
                    status: "Failed",
                  },
                ],
              };
            }
            case "run_task":
              if (body.operation?.kind === "check") {
                window.check = {
                  ...body.operation,
                  ticket: "run1",
                  detail: "Unexpected duplicate",
                  elapsed_ms: 15,
                  status: "Failed",
                };
                t.status = "Failed";
                return;
              }
              if (body.operation?.kind === "repair") {
                window.repair = body;
                window.check.repair = body.action;
                t.status = "Finished";
                return;
              }
              if (body.reviewer) {
                window.review = body;
                return;
              }
              window.sent = body.prompt;
              state.previews = { [t.id]: "Streaming answer" };
              window.allowedAgents = body.allowAgents;
              window.agentLimits = body.agentLimits;
              if (t.title === "New chat") t.title = body.prompt.split("\n")[0];
              t.agent_count = 3;
              t.agent_revision = 1;
              window.finishChild = () => {
                t.agent_revision = 2;
                window.onChange({ event: "changed" });
              };
              t.status = "Approval";
              t.last_message_id = 2;
              t.tokens = 18200;
              state.approvals[t.id] = [
                {
                  key: "k",
                  agent: "Ada",
                  command: "npm run index:local",
                  reason: "Rebuild fixture",
                  cwd: "/tmp/Atlas",
                },
              ];
              return;
            case "respond":
              state.approvals[t.id] = [];
              t.unread = true;
              t.status = "Finished";
              t.last_message_id = 6;
              state.steering = {
                "Fix sign-in redirect": "codex-key",
                "Add loading states": "claude-key",
              };
              for (const [name, status] of [
                ["Fix sign-in redirect", "Running"],
                ["Update search index", "Approval"],
                ["Add loading states", "Running"],
                ["Export audit log", "Queued"],
                ["Cache workspace data", "Queued"],
              ])
                state.tasks.push({
                  ...t,
                  id: name,
                  title: name,
                  status,
                  branch: "cadence/" + crypto.randomUUID(),
                  provider: name.startsWith("Add") ? "claude" : "codex",
                });
              return;
            case "dismiss":
              t.warned = true;
              state.quotas = [
                {
                  id: 1,
                  provider: "codex",
                  name: "codex",
                  kind: "primary",
                  minutes: 300,
                  reset: Math.floor(Date.now() / 1000) + 3600,
                  used: 94,
                  dismissed: false,
                },
              ];
              return;
            case "refresh_limits":
              window.reads = (window.reads ?? 0) + 1;
              state.slots = { used: 2, detached: 1, uncertain: 1 };
              state.resets = 2;
              state.quotas = [
                {
                  id: 1,
                  provider: "codex",
                  name: "codex",
                  kind: "primary",
                  minutes: 300,
                  reset: Math.floor(Date.now() / 1000) + 14700,
                  used: 94,
                  dismissed: true,
                },
                {
                  id: 2,
                  provider: "codex",
                  name: "codex",
                  kind: "secondary",
                  minutes: 10080,
                  reset: Math.floor(Date.now() / 1000) + 93600,
                  used: 51,
                  dismissed: false,
                },
                {
                  id: 3,
                  provider: "codex",
                  name: "Spark",
                  kind: "primary",
                  minutes: 10080,
                  reset: Math.floor(Date.now() / 1000) + 93600,
                  used: 0,
                  dismissed: false,
                },
              ];
              return;
            case "dismiss_quota":
              state.quotas[0].dismissed = true;
              return;
            case "inspect":
              window.inspected = body;
              return "";
            case "erase":
              window.erased = body.id;
              return;
          }
        },
      };
    });
    await p.goto("https://app.test/?empty");
    const click = (n) =>
      p.getByRole("button", { name: n, exact: true }).first().click();
    const shot = async (n) =>
      process.env.SHOTS &&
      p.screenshot({ path: process.env.SHOTS + "/" + n + ".png" });
    const setup = p.getByRole("dialog", { name: "Agent setup" });
    await setup.getByText("Other agents").waitFor();
    assert.equal(await setup.getByText("Not installed in Cadence").count(), 4);
    await click("Continue");
    assert.equal(
      await p.evaluate(
        () => window.releaseChecks || window.updated || window.signedIn,
      ),
      undefined,
    );
    await p.evaluate(() => localStorage.clear());
    await p.goto("https://app.test/?first");
    await p.waitForSelector("h1");
    await p.evaluate(() => document.fonts.ready);
    assert.equal(
      await p.evaluate(() => getComputedStyle(document.body).fontSize),
      "16px",
    );
    assert.ok(
      await p.evaluate(() =>
        [...document.fonts].some(
          (f) => f.family === "IBM Plex Sans" && f.status === "loaded",
        ),
      ),
    );
    await setup.getByText("Detected on this Mac").waitFor();
    await setup.getByText("Other agents").waitFor();
    await setup.getByText(/CLI found/).waitFor();
    assert.equal(
      await setup.getByText("Saved login", { exact: true }).count(),
      2,
    );
    await shot("setup");
    await click("Configure Codex");
    await setup.getByText("'/tmp/codex' login").waitFor();
    await click("Configure Cursor");
    assert.equal(await p.evaluate(() => window.releaseChecks), undefined);
    await click("Review installation");
    await setup.getByText(/Install Cursor 2026/).waitFor();
    assert.deepEqual(await p.evaluate(() => window.releaseChecks), ["cursor"]);
    await click("Cancel");
    assert.equal(await p.evaluate(() => window.updated), undefined);
    await click("Review installation");
    await click("Install Cursor 2026.12.15-99da7c2");
    await click("Sign in with Cursor");
    await setup.getByText("123 456").waitFor();
    await click("Cancel sign-in");
    await setup.getByText("Sign-in cancelled.").waitFor();
    await click("Sign in with Cursor");
    await setup.getByText("123 456").waitFor();
    await p.evaluate(() => window.completeLogin());
    await setup
      .locator(".setupRow")
      .filter({ hasText: "Cursor" })
      .getByText("Saved login", { exact: true })
      .waitFor();
    await click("Continue");
    await p.goto("https://app.test/");
    await p.waitForSelector("h1");
    assert.equal(await p.getByRole("dialog").count(), 0);
    await click("Agent setup");
    await setup.getByText("Detected on this Mac").waitFor();
    await p.keyboard.press("Escape");
    await shot("home");
    await click("Agent updates");
    const updates = p.getByRole("dialog");
    await updates.getByText(/0.178.0/).waitFor();
    await updates.getByRole("checkbox", { name: /Codex/ }).check();
    await updates.getByRole("checkbox", { name: /Claude/ }).check();
    await click("Review updates");
    await shot("updates");
    await click("Cancel");
    assert.equal(await p.evaluate(() => window.updated), undefined);
    await click("Review updates");
    await click("Update");
    await updates.getByText("Signature check failed").waitFor();
    await updates.getByText("Installed and verified").waitFor();
    assert.deepEqual(await p.evaluate(() => window.updated), [
      "codex",
      "claude",
    ]);
    await p.keyboard.press("Escape");
    await p
      .getByRole("button", { name: "Add project", exact: true })
      .last()
      .click();
    await shot("sources");
    await p.getByRole("option", { name: /Local folder/ }).click();

    // Adding a project opens a chat straight away, without a form.
    await p.waitForSelector("textarea");
    await p.locator("aside").getByText("New chat", { exact: true }).waitFor();
    const useTitle = p.getByRole("button", {
      name: "Use chat title as prompt",
    });
    assert.equal(await useTitle.count(), 0);
    const renameChat = async (name) => {
      await p.getByTitle("Rename chat").click();
      await p.getByLabel("Chat name").fill(name);
      await click("Save name");
      await p.locator("aside").getByText(name, { exact: true }).waitFor();
    };
    await renameChat("Retry failed requests");
    assert.equal(await p.getByTitle("Task actions").count(), 0);
    const usage = p.getByRole("button", { name: "Usage overview" });
    const card = p.locator("#usage-card");
    await usage.focus();
    await card.getByRole("button", { name: /Task tokens/ }).click();
    await p.getByLabel(/Task token limit/).fill("20000");
    await click("Save limit");
    await p.keyboard.press("Escape");
    await shot("task");
    await useTitle.click();
    const draft = p.locator("textarea");
    assert.equal(await draft.inputValue(), "Retry failed requests");
    assert.ok(await draft.evaluate((el) => el === document.activeElement));
    assert.equal(await useTitle.count(), 0);
    await draft.fill("");
    await click("Reference a task file");
    await p.waitForFunction(() =>
      document.querySelector("textarea").value.includes("@src/retry.ts"),
    );
    const original = await draft.inputValue();
    assert.equal(await useTitle.count(), 0);
    await draft.evaluate((el) => el.setSelectionRange(2, 5));
    await click("Record prompt");
    await p.getByText("Testing voice").waitFor();
    await shot("recording");
    assert.ok(
      await p
        .getByRole("button", { name: "Review before sending" })
        .isDisabled(),
    );
    await click("Discard recording");
    assert.equal(await draft.inputValue(), original);
    await click("Record prompt");
    await click("Stop recording");
    assert.equal(
      await draft.inputValue(),
      original.slice(0, 2) + "Spoken prompt" + original.slice(5),
    );
    await draft.fill(original);
    await draft.evaluate((el) => el.setSelectionRange(2, 5));
    await p.evaluate(() => (window.micDenied = true));
    await click("Record prompt");
    await click("Start macOS Dictation");
    await p.getByText("Use the macOS Dictation shortcut.").waitFor();
    await p
      .getByRole("button", { name: "Start macOS Dictation" })
      .press("Enter");
    await p.locator(".error").waitFor({ state: "hidden" });
    assert.deepEqual(await p.evaluate(() => window.dictationCalls), [
      ["TEXTAREA", 2, 5, original],
      ["TEXTAREA", 2, 5, original],
    ]);
    assert.equal(await draft.inputValue(), original);
    assert.equal(await p.getByRole("dialog").count(), 0);
    const chooseModel = p.getByRole("button", { name: /Choose model/ });
    for (const [name, modes] of [
      ["Cursor", 2],
      ["Kimi", 4],
    ]) {
      await chooseModel.click();
      await click(name + " models");
      await click(name.toLowerCase() + " test model");
      await p.getByLabel("Message " + name).waitFor();
      await p.keyboard.press("Escape");
      await p.getByRole("combobox", { name: "Chat permissions" }).click();
      await p.getByRole("listbox").waitFor();
      assert.equal(await p.getByRole("option").count(), modes);
      assert.equal(
        await p.getByRole("option", { name: /Full access/ }).count(),
        0,
      );
      await p.keyboard.press("Escape");
    }
    await chooseModel.click();
    await click("Codex models");
    await p.getByLabel("Search models").fill("6.3");
    await click("GPT-6.3-Astra");
    await p.waitForFunction(() => window.choice?.model === "gpt-6.3-astra");
    await p.getByLabel("Search models").fill("");
    // Crossing another row on the way to the speed controls keeps the choice.
    await p.getByRole("button", { name: "GPT-6.2-Sol", exact: true }).hover();
    await click("Fast");
    await p.waitForFunction(() => window.choice?.fast);
    assert.equal(await p.evaluate(() => window.choice.model), "gpt-6.3-astra");
    await click("High");
    await p.waitForFunction(() => window.choice?.effort === "high");
    await chooseModel.click();
    await p.getByText("Persistent", { exact: true }).waitFor();
    await shot("models");
    await click("Claude models");
    await p.getByRole("button", { name: "Sonnet", exact: true }).waitFor();
    assert.ok(
      await p.getByRole("button", { name: "Fast", exact: true }).isDisabled(),
    );
    await click("Codex models");
    await p.keyboard.press("Escape");
    await p.locator(".modelPanel").waitFor({ state: "hidden" });
    const dialog = p.getByRole("dialog");
    const action = (name) =>
      dialog.getByRole("button", { name, exact: true }).first().click();
    const dropdown = (name) => p.getByRole("combobox", { name, exact: true });
    const option = (label) =>
      p.getByRole("option", { name: label, exact: typeof label === "string" });
    async function choose(name, label) {
      await dropdown(name).click();
      await option(label).click();
    }
    async function modeCheck(initial, provider) {
      const trigger = dropdown("Chat permissions");
      assert.equal(await trigger.innerText(), initial);
      await trigger.click();
      const list = p.getByRole("listbox");
      await list.waitFor();
      assert.equal(await list.getByRole("option").count(), 5);
      await list
        .getByText(
          provider === "claude"
            ? /edit files in this workspace without asking/
            : /sandboxed commands/,
        )
        .waitFor();
      await shot("permissions-" + provider);
      await p.keyboard.press("Escape");
      await list.waitFor({ state: "hidden" });
      assert.equal(await trigger.innerText(), initial);
      await choose("Chat permissions", /^Auto/);
      await trigger.getByText("Auto").waitFor();
      await choose("Chat permissions", /^Full access/);
      await action("Allow full access");
      assert.equal(await p.evaluate(() => window.modeChange.mode), "auto");
      await action("Cancel");
      assert.equal(await trigger.innerText(), "Auto");
      await choose("Chat permissions", /^Full access/);
      await dialog.getByRole("checkbox").check();
      await action("Allow full access");
      await trigger.getByText("Full access").waitFor();
      assert.equal(
        await p.evaluate(() => window.modeChange.confirmDanger),
        true,
      );
      await choose("Chat permissions", /^Read-only/);
      await trigger.getByText("Read-only").waitFor();
      await choose("Chat permissions", /^Use project default/);
      await p.waitForFunction(() => window.modeChange.mode === null);
      assert.equal(await trigger.innerText(), initial);
      await choose("Chat permissions", /^Supervised/);
      await p.waitForFunction(() => window.modeChange.mode === "supervised");
    }
    await chooseModel.click();
    await p
      .locator(".modelPanel")
      .getByRole("button", { name: "Supervised" })
      .click();
    await option(/^Full access/).waitFor();
    await p.keyboard.press("Escape");
    await p.getByRole("listbox").waitFor({ state: "hidden" });
    await modeCheck("Supervised", "codex");
    await shot("composer");
    await click("Commit & push");
    await dialog.getByLabel("Commit message").fill("Fix retry");
    await shot("checkout");
    await action("Commit & push");
    await action("Cancel");
    assert.equal(await p.evaluate(() => window.gitWrite), undefined);
    await action("Commit & push");
    await action("Confirm commit and push");
    await p.waitForFunction(() => window.gitWrite?.operation.push);
    assert.equal(
      await p.evaluate(() => window.gitWrite.operation.key),
      "snapshot",
    );
    await action("Branches");
    await choose("Git checkout", "Project checkout");
    await action("Switch");
    await action("Confirm switch branch");
    await p.waitForFunction(
      () =>
        window.gitWrite?.operation.branch === "fix" &&
        !window.gitWrite.target.id,
    );
    await action("Track & switch");
    await action("Confirm track remote branch");
    await p.waitForFunction(
      () =>
        window.gitWrite.operation.track &&
        window.gitWrite.operation.branch === "topic",
    );
    await action("Pull requests");
    await action("New pull request");
    const head = dialog.getByRole("combobox", { name: "Head branch" });
    await head.fill("fi");
    await option("fix").click();
    assert.equal(await head.inputValue(), "fix");
    await head.fill("unlisted-branch");
    await dialog.getByLabel("Title", { exact: true }).fill("Test draft");
    await dialog.getByLabel("Create as draft").check();
    await action("Review pull request");
    await action("Confirm create pull request");
    await p.waitForFunction(
      () =>
        window.githubWrite?.kind === "create_pull" &&
        window.githubWrite.draft &&
        window.githubWrite.base === "main" &&
        window.githubWrite.head === "unlisted-branch",
    );
    await dialog.getByText("Fix retries").click();
    await action("Files");
    await dialog.getByText(/retry.ts ·/).click();
    await shot("pull");
    await action("Inline comments");
    await dialog.getByText("Check timeout").waitFor();
    await action("Checks");
    await dialog.getByText(/Build success/).waitFor();
    await action("Approve");
    await action("Confirm Approve");
    await p.waitForFunction(() => window.githubWrite?.event === "APPROVE");
    await choose("Merge method", "Rebase");
    await action("Merge PR");
    await action("Confirm merge PR");
    await p.waitForFunction(
      () =>
        window.githubWrite?.kind === "merge" &&
        window.githubWrite.method === "rebase" &&
        window.githubWrite.sha === "a".repeat(40),
    );
    await action("Issues");
    await action("New issue");
    await dialog.getByLabel("Title", { exact: true }).fill("Report timeout");
    await action("Review issue");
    await action("Confirm create issue");
    await p.waitForFunction(
      () =>
        window.githubWrite?.kind === "create_issue" &&
        window.githubWrite.title === "Report timeout",
    );
    await dialog.getByText("Fix retries").click();
    await dialog.getByLabel("Comment or review").fill("Reviewed");
    await action("Comment");
    await action("Confirm post comment");
    await p.waitForFunction(() => window.githubWrite?.kind === "comment");
    await action("Actions");
    await dialog.getByText("Check retries").click();
    await dialog.getByText("Test failure").waitFor();
    await action("Rerun failed jobs");
    await action("Confirm rerun failed jobs");
    await p.waitForFunction(
      () => window.githubWrite?.action === "rerun-failed-jobs",
    );
    await p.keyboard.press("Escape");
    await dialog.waitFor({ state: "hidden" });
    await click("Project guide");
    await dialog
      .getByLabel("Project notes")
      .fill("[apps/web] web only\n[api] api only");
    await dialog.getByLabel("Local check command").fill("npm test");
    await click("Save project guide");
    await choose("Engineering mode", /^Quick/);
    await p.fill("textarea", "Please check local indexes.");
    await p.keyboard.press("Enter");
    const codexHelpers = dialog.getByLabel(
      "Allow Codex subagents for this turn",
    );
    assert.equal(await codexHelpers.isChecked(), false);
    await codexHelpers.check();
    await dialog.getByLabel("Max helpers").fill("9");
    await click("Send to Codex");
    assert.equal(await dialog.isVisible(), true);
    await codexHelpers.uncheck();
    assert.equal(
      await dialog.getByLabel("Prompt to send").inputValue(),
      "Please check local indexes.",
    );
    await p.keyboard.press("Escape");
    await choose("Engineering mode", /^Thorough/);
    await p.focus(".composer textarea");
    await p.keyboard.press("Enter");
    await dialog.getByText("Edit criteria and project context").click();
    await choose("Package context", "apps/web/package.json");
    await dialog
      .getByRole("textbox", { name: "Done when" })
      .fill("No duplicates after retry.");
    const preview = dialog.getByLabel("Prompt to send");
    assert.match(await preview.inputValue(), /web only/);
    const plainBrief = await preview.inputValue();
    await codexHelpers.check();
    assert.match(await preview.inputValue(), /independent work/);
    await codexHelpers.uncheck();
    assert.equal(await preview.inputValue(), plainBrief);
    assert.doesNotMatch(await preview.inputValue(), /api only/);
    await preview.fill((await preview.inputValue()) + " Edited.");
    assert.ok(
      await dialog.getByRole("textbox", { name: "Done when" }).isDisabled(),
    );
    await dialog.getByText("Edit criteria and project context").click();
    await shot("brief");
    await click("Send to Codex");
    await p.getByText("Streaming answer").waitFor();
    assert.match(
      await p.evaluate(() => window.sent),
      /No duplicates after retry.[\s\S]*Edited.$/,
    );
    await p.waitForSelector(".request");
    await p.locator(".request").getByText("Ada").waitFor();
    await shot("approval");
    await click("Summary");
    await p.getByRole("dialog").getByText("retries").waitFor();
    await p.keyboard.press("Escape");
    await click("Dismiss warning");
    await p.getByText("Low Codex allowance").waitFor();
    await p.keyboard.press("Escape");
    await p.locator("#notice").waitFor({ state: "hidden" });
    const agents = p.getByRole("button", { name: "Agent activity, 3 agents" });
    const report = p.locator("#agent-report");
    assert.equal(await p.evaluate(() => window.allowedAgents), false);
    await agents.click();
    await report.getByText("Codex").waitFor();
    await report.getByText("Failed", { exact: true }).waitFor();
    await report.getByText("Check retry policy").click();
    await report.getByText("Read · retry.ts").waitFor();
    await p.evaluate(() => window.finishChild());
    await report.getByText("Retries stop after three attempts.").waitFor();
    await report.getByText("Read · retry.ts").waitFor();
    await shot("agent-activity");
    await p.keyboard.press("Escape");
    await report.waitFor({ state: "hidden" });
    assert.ok(await agents.evaluate((el) => el === document.activeElement));
    await p.getByRole("button", { name: /Code progress/ }).click();
    await dialog.getByText("+const limit = 3;").waitFor();
    await dialog.getByRole("button", { name: /src\/test.ts/ }).click();
    await dialog.getByText("+expect(retry).toPass()").waitFor();
    await p.waitForFunction(() => window.progressReads >= 3);
    await shot("progress");
    await p.keyboard.press("Escape");
    await dialog.waitFor({ state: "hidden" });
    await click("Allow once");
    await p.getByRole("button", { name: "Usage overview" }).click();
    await p.getByRole("button", { name: /Task tokens/ }).click();
    await dialog.getByText("90 ms", { exact: true }).waitFor();
    await p.keyboard.press("Escape");
    await click("Review changes");
    await p.evaluate(() => document.fonts.ready);
    assert.ok(
      await p.evaluate(() =>
        [...document.fonts].some(
          (f) => f.family === "Lilex" && f.status === "loaded",
        ),
      ),
    );
    assert.equal(
      await p
        .locator(".ln")
        .first()
        .evaluate((el) => getComputedStyle(el).fontSize),
      "14px",
    );
    await shot("review");
    await click("Run checks");
    assert.equal(
      await dialog.getByLabel("Check command").inputValue(),
      "npm test",
    );
    const runChecks = dialog.getByRole("button", {
      name: "Run approved checks",
    });
    assert.ok(await runChecks.isDisabled());
    await dialog.getByLabel(/Approve this command/).check();
    await dialog.getByLabel("Check command").fill("npm run validate");
    assert.ok(await runChecks.isDisabled());
    await dialog.getByLabel(/Approve this command/).check();
    await shot("run-checks");
    await runChecks.click();
    await click("Review changes");
    await p.locator(".checkReport summary").click();
    await click("Fix failed checks");
    assert.match(await preview.inputValue(), /Unexpected duplicate/);
    await click("Send to Codex");
    await p.waitForFunction(() => window.repair?.operation.ticket === "run1");
    await click("Review changes");
    await p.locator(".checkReport summary").click();
    assert.equal(await p.getByText("Fix failed checks").count(), 0);
    await click("Recheck repair");
    assert.equal(
      await dialog.getByLabel("Check command").inputValue(),
      "npm run validate",
    );
    assert.ok(await runChecks.isDisabled());
    await p.keyboard.press("Escape");
    await click("Ask reviewer");
    await click("Send patch for review");
    await p.waitForFunction(
      () => window.review?.reviewer.key === "f".repeat(64),
    );
    await click("Review changes");
    await click("Apply locally");
    await click("Apply to main");
    await p.waitForFunction(() => window.applied?.key === "f".repeat(64));
    await p.waitForSelector(".worklog");
    await p.waitForFunction(() => window.readTask);
    await shot("finish");
    await usage.hover();
    await card.waitFor();
    assert.equal(await p.evaluate(() => window.reads), undefined);
    await p.mouse.move(554, 111);
    await card.waitFor({ state: "hidden" });
    await usage.focus();
    await card.waitFor();
    await p.keyboard.press("Escape");
    await card.waitFor({ state: "hidden" });
    await click("Refresh Codex usage");
    await card.getByText("2 resets available").waitFor();
    const selectedStyle = await p
      .locator('aside .item[aria-current="true"]')
      .evaluate((row) => {
        const style = getComputedStyle(row);
        return [style.borderLeftWidth, style.boxShadow, style.backgroundColor];
      });
    assert.deepEqual(selectedStyle.slice(0, 2), ["0px", "none"]);
    assert.notEqual(selectedStyle[2], "rgba(0, 0, 0, 0)");
    await shot("usage");
    assert.ok((await card.innerText()).includes("Weekly"));
    await click("Show remaining");
    assert.ok((await card.innerText()).includes("49%"));
    await click("Show used");
    await card.getByText("2 / 3 slots in use").waitFor();
    await card.getByText("1 detached · 1 awaiting verification").waitFor();
    await click("Parallel tasks");
    await p.getByRole("dialog").waitFor();
    assert.ok(await p.getByRole("button", { name: "Save limit" }).isDisabled());
    await p.keyboard.press("Escape");
    await card.waitFor({ state: "hidden" });

    assert.equal(await p.evaluate(() => window.historyReads), 2);
    assert.equal(await p.locator(".worklog p").count(), 0);
    await p.locator(".worklog summary").click();
    await p.waitForSelector(".worklog p");
    assert.ok((await p.innerText(".worklog")).includes("retry.ts"));
    await click("Task messages");
    await choose("Destination", /Add loading states/);
    await dialog.getByLabel("Share final replies with this task").check();
    await dialog.getByLabel("One-time update").fill("Please check the loader.");
    await shot("task-messages");
    await click("Send update");
    await dialog.waitFor({ state: "hidden" });
    assert.equal(await p.evaluate(() => window.updateSent.key), "claude-key");
    await click("Task messages");
    assert.ok(
      await dialog.getByLabel("Share final replies with this task").isChecked(),
    );
    await p.keyboard.press("Escape");
    for (const [title, provider] of [
      ["Fix sign-in redirect", "Codex"],
      ["Add loading states", "Claude"],
    ]) {
      await p.locator("aside").getByText(title, { exact: true }).click();
      await p.locator(".compacted").waitFor();
      await p.getByRole("button", { name: "Stop", exact: true }).waitFor();
      await p.locator(".taskUpdate summary").last().click();
      await click("Use in draft");
      const input = p.getByLabel("Message " + provider);
      assert.match(await input.inputValue(), /Packaging and signature/);
      await input.fill("Focus on tests for " + provider);
      await click("Steer");
      await click("Steer " + provider);
      await dialog.waitFor({ state: "hidden" });
      await p.getByText("Steer · Provider accepted").waitFor();
      assert.equal(await input.inputValue(), "");
      assert.equal(
        await p.evaluate(() => window.updateSent.key),
        provider.toLowerCase() + "-key",
      );
      await shot("steer-" + provider);
    }
    await p
      .locator("aside")
      .getByText("Retry failed requests", { exact: true })
      .click();
    await p.getByTitle("Hide sidebar").click();
    assert.equal(await p.locator("aside:visible").count(), 0);
    await p.getByTitle("Show sidebar").click();
    await click("Open in Terminal");
    await p.waitForFunction(() => window.inspected?.terminal === true);
    assert.equal(await dialog.count(), 0);
    await p.setViewportSize({ width: 760, height: 560 });
    assert.ok(await p.evaluate(() => document.body.scrollWidth <= innerWidth));
    const checkCompactLayout = async () => {
      for (const selector of [".column header", ".tools", ".foot"]) {
        assert.ok(
          await p
            .locator(selector)
            .evaluate((el) => el.scrollWidth <= el.clientWidth),
          selector + " overflowed the window",
        );
      }
      assert.ok(
        await p
          .locator(".workspaceState")
          .evaluate((el) => el.clientHeight <= 24),
        "Workspace status should fit on one line",
      );
    };
    await checkCompactLayout();
    await shot("finished-small");
    await renameChat(
      "Investigate intermittent failures while synchronizing a large workspace across agents",
    );
    await checkCompactLayout();
    await shot("long-title-small");
    await renameChat("Retry failed requests");

    await usage.hover();
    await card.waitFor();
    assert.ok(
      await card.evaluate(
        (el) =>
          el.getBoundingClientRect().top >= 0 &&
          el.scrollWidth <= el.clientWidth,
      ),
    );
    await p.keyboard.press("Escape");
    await click("Add project");
    await p.getByRole("option", { name: /GitHub/ }).click();
    await p.getByLabel("GitHub owner/repository").fill("abc/Example");
    assert.equal(
      await p.getByLabel("Local folder name").inputValue(),
      "Example",
    );
    await click("Choose folder & clone");
    await p.getByText("Ready in Example").waitFor();
    await p.locator('.projectHeading[title="/tmp/Example"]').waitFor();
    await click("Switch project");
    await shot("switch");
    await dialog.getByRole("combobox").fill("atlas");
    await p.keyboard.press("Enter");
    await p.waitForSelector("textarea");
    await p.keyboard.press("Meta+1");
    await p.getByText("Ready in Example").waitFor();
    await p.keyboard.press("Meta+Alt+n");
    await p.getByText("Choose a project", { exact: true }).waitFor();
    await p.keyboard.press("Meta+2");
    await p.waitForSelector("textarea");
    await p.keyboard.press("Meta+k");
    await p.getByPlaceholder(/Search titles/).fill("retry failed");
    await p.getByRole("dialog").getByText("Retry failed requests").click();
    await p.waitForSelector("textarea");
    await click("Project settings");
    const advanced = dialog.locator("summary").filter({ hasText: "Advanced" });
    const command = p.getByLabel("Worktree setup");
    async function expectSettingsFrame() {
      assert.ok(
        await dialog
          .locator(".projectPath")
          .evaluate(
            (el) => el.clientHeight > 0 && el.scrollHeight <= el.clientHeight,
          ),
        "Project path should remain readable while scrolling",
      );
      assert.ok(
        await dialog.evaluate((el) => {
          const frame = el.getBoundingClientRect();
          const heading = el.querySelector("h2").getBoundingClientRect();
          const save = el
            .querySelector(".settings > button")
            .getBoundingClientRect();
          return (
            heading.top >= frame.top &&
            save.bottom <= frame.bottom &&
            el.scrollWidth <= el.clientWidth
          );
        }),
        "Settings should scroll inside the dialog, keeping the heading and Save visible",
      );
    }
    await advanced.waitFor();
    await expectSettingsFrame();
    assert.ok(await command.isHidden());
    assert.ok(await dropdown("Default permissions").isHidden());
    await shot("settings-compact");
    await p.getByLabel("Trust Claude Code").check();
    await p.getByLabel("Cross-provider review").check();
    await advanced.focus();
    await p.keyboard.press("Enter");
    await dropdown("Parallel agents").getByText("Use global limit").waitFor();
    await choose("Parallel agents", "2");
    await dropdown("Default permissions").click();
    await option("Read-only").waitFor();
    await shot("project-permissions");
    await p.keyboard.press("Escape");
    await p.getByRole("listbox").waitFor({ state: "hidden" });
    assert.ok(await dialog.isVisible());
    await dropdown("Default permissions").press("Enter");
    await option("Read-only").waitFor();
    await p.locator("[role=option]:focus").waitFor();
    await p.keyboard.press("End");
    await p
      .locator("[role=option]:focus")
      .filter({ hasText: "Read-only" })
      .waitFor();
    await p.keyboard.press("Enter");
    await dropdown("Default permissions").getByText("Read-only").waitFor();
    await shot("settings-advanced");
    await command.fill("npm ci");
    await dialog.getByText("Shell environment").click();
    await dialog.getByText(/bin\/sh at the worktree root/).waitFor();
    await dialog.getByText("Shell environment").click();
    const save = dialog.getByRole("button", { name: "Save", exact: true });
    assert.ok(await save.isDisabled());
    await p.getByLabel("Approve this exact command").check();
    await command.fill("npm test");
    assert.ok(await save.isDisabled());
    await advanced.click();
    await advanced.getByText("Setup needs approval").waitFor();
    assert.ok(await save.isDisabled());
    await advanced.click();
    await p.getByLabel("Approve this exact command").check();
    await p.getByLabel("Approve this exact command").scrollIntoViewIfNeeded();
    await expectSettingsFrame();
    await shot("settings");
    await save.click();
    await p.waitForFunction(
      () =>
        window.savedPolicy?.settings.claude_trusted &&
        window.savedPolicy.approveSetup,
    );
    assert.equal(
      await p.evaluate(() => window.savedPolicy.settings.concurrency),
      2,
    );
    await click("Project settings");
    await advanced.getByText("Worktree setup enabled").waitFor();
    assert.ok(await command.isHidden());
    await save.click();
    await dialog.waitFor({ state: "hidden" });
    const saved = await p.evaluate(() => window.savedPolicy);
    assert.equal(saved.settings.mode, "read-only");
    assert.equal(saved.settings.concurrency, 2);
    assert.equal(saved.settings.setup, "npm test");
    assert.equal(saved.approveSetup, false);
    await click("Review changes");
    await click("Ask reviewer");
    await choose("Reviewer", /^Claude/);
    await click("Send patch for review");
    await p.waitForFunction(
      () => window.review?.reviewer.provider === "claude",
    );
    await p.evaluate(() => (window.micDenied = false));
    await click("Record prompt");
    await p.getByText("Testing voice").waitFor();
    await p.keyboard.press("Meta+n");
    await p.getByText("Ready in Atlas").waitFor();
    await p.waitForFunction(() => window.discards === 2);
    assert.equal(await draft.inputValue(), "");
    await chooseModel.click();
    await click("Claude models");
    await p.getByRole("button", { name: "Sonnet", exact: true }).click();
    await p.waitForFunction(() => window.choice?.provider === "claude");
    await p.getByRole("button", { name: "Sonnet", exact: true }).waitFor();
    assert.ok(
      await p
        .locator(".modelPanel")
        .evaluate(
          (el) =>
            el.getBoundingClientRect().top >= 0 &&
            el.scrollWidth <= el.clientWidth,
        ),
    );
    await shot("picker-small");
    await p.keyboard.press("Escape");
    await modeCheck("Read-only", "claude");
    await click("GitHub");
    await dialog.getByText("Fix retries").waitFor();
    await shot("github-small");
    await p.keyboard.press("Escape");
    await choose("Engineering mode", /^Debug/);
    await p.getByLabel("Message Claude").fill("Check settings");
    await p.keyboard.press("Enter");
    await p.getByText("npm test", { exact: true }).waitFor();
    const delegation = dialog.getByRole("checkbox", {
      name: /Allow Claude subagents/,
    });
    assert.equal(await delegation.isChecked(), false);
    assert.match(await preview.inputValue(), /Reproduce before editing/);
    await delegation.check();
    await dialog.getByLabel("Max helpers").fill("3");
    await dialog.getByLabel("Turn token limit").fill("60000");
    await shot("limits-small");
    await click("Send to Claude");
    await p.getByText("Allow this file change once?").waitFor();
    await checkCompactLayout();
    assert.ok(
      await p.locator(".sessions").evaluate((el) => {
        const selected = el
          .querySelector('[aria-current="true"]')
          .getBoundingClientRect();
        const bounds = el.getBoundingClientRect();
        return selected.top >= bounds.top && selected.bottom <= bounds.bottom;
      }),
      "Selected chat status should fit above Code progress",
    );
    await shot("approval-small");
    assert.equal(await p.evaluate(() => window.allowedAgents), true);
    assert.deepEqual(await p.evaluate(() => window.agentLimits), {
      helpers: 3,
      tokens: 60000,
    });
    await agents.click();
    await report.getByText("Claude").waitFor();
    await report.getByText("Run regression tests").click();
    await shot("agent-activity-small");
    assert.ok(
      await report.evaluate(
        (el) =>
          el.scrollWidth <= el.clientWidth &&
          el.getBoundingClientRect().left >= 0,
      ),
    );
    await p.locator("textarea").click({ position: { x: 12, y: 12 } });
    await report.waitFor({ state: "hidden" });
    await click("Add project");
    await p.getByRole("option", { name: /New project/ }).click();
    await p.getByLabel("Project name").fill("Notes");
    await click("Choose folder & create");
    await p.getByText("Ready in Notes").waitFor();
    const noGitControls = async () => {
      assert.equal(await p.locator(".gitDock, button.changes").count(), 0);
      assert.equal(
        await p
          .getByRole("button", {
            name: /^(Pull requests|Issues|GitHub|Review changes)$/,
          })
          .count(),
        0,
      );
      assert.equal(await p.locator(".tabler-icon-git-branch").count(), 0);
    };
    await noGitControls();
    await p.getByTitle("Rename chat").click();
    await p.getByLabel("Chat name").fill("Summarize notes");
    await click("Save name");
    await click("Project guide");
    await dialog.getByLabel("Project notes").waitFor();
    assert.equal(await dialog.getByLabel("Local check command").count(), 0);
    await p.keyboard.press("Escape");
    await p.evaluate(() => window.detach());
    await click("Force stop");
    await action("Cancel");
    await click("Force stop");
    await action("Force stop run");
    await p.getByText(/No saved session is available/).waitFor();
    assert.equal(await p.locator("button.changes").count(), 0);
    assert.equal(await p.getByText("Isolated worktree").count(), 0);
    await click("Project settings");
    await p.getByRole("dialog").waitFor();
    await advanced.click();
    assert.equal(await p.getByLabel("Worktree setup").count(), 0);
    assert.equal(await dropdown("Parallel agents").count(), 0);
    await p.keyboard.press("Escape");
    await chooseModel.click();
    await click("Codex models");
    await click("GPT-6.3-Astra");
    await p.getByLabel("Message Codex").waitFor();
    await p.keyboard.press("Escape");
    await p.getByLabel("Message Codex").fill("Summarize notes");
    await p.keyboard.press("Enter");
    await p.getByText(/Edits go directly into the original folder/).waitFor();
    await p.keyboard.press("Escape");
    await p.evaluate(() => {
      window.long = true;
    });
    await click("Refresh Codex usage");
    await p.keyboard.press("Escape");
    await p.getByText("Long message 161", { exact: true }).waitFor();
    await click("Older messages");
    await p.getByText("Long message 101", { exact: true }).waitFor();
    assert.equal(await p.locator(".prompt").count(), 60);
    await click("Older messages");
    await p.getByText("Long message 1", { exact: true }).waitFor();
    assert.equal(await p.locator(".prompt").count(), 41);
    await click("Latest");
    await p.getByText("Long message 161", { exact: true }).waitFor();
    assert.equal(await p.locator(".prompt").count(), 60);
    await p.evaluate(() => {
      window.long = false;
    });
    const rail = p.locator("aside");
    await p.getByLabel("Message Codex").fill("Notes draft");
    await rail.getByRole("button", { name: /^All / }).click();
    await rail.getByText("Retry failed requests").click();
    await p.getByRole("button", { name: "Manage branches" }).waitFor();
    await p
      .getByRole("button", { name: "Pull requests", exact: true })
      .waitFor();
    await rail.getByText("Summarize notes").click();
    await noGitControls();
    assert.equal(
      await p.getByLabel("Message Codex").inputValue(),
      "Notes draft",
    );
    await rail.getByRole("button", { name: /^Needs you/ }).click();
    await rail.getByText("Update search index").waitFor();
    // A reclaimed task needs attention until its next explicit turn.
    assert.equal(await rail.getByText("Summarize notes").count(), 1);
    assert.equal(await rail.getByText("Export audit log").count(), 0);
    await rail.getByRole("button", { name: /^All / }).click();
    assert.equal(await rail.getByText("Continue claude plan").count(), 0);
    await click("CLI sessions");
    await click("Show CLI sessions");
    const atlas = rail
      .locator("section")
      .filter({ has: p.locator('.projectHeading[title="/tmp/Atlas"]') });
    await atlas.getByText(/Show .* more/).click();
    await atlas.getByText("Continue claude plan").waitFor();
    assert.equal(await atlas.getByText("Atlas-wt", { exact: true }).count(), 2);
    await p.setViewportSize({ width: 1160, height: 780 });
    await rail.locator(".sessions").evaluate((el) => {
      el.scrollTop = 0;
    });
    await shot("unified");
    await atlas.locator(".projectHeading").click();
    assert.equal(await rail.getByText("Continue claude plan").count(), 0);
    await atlas.locator(".projectHeading").click();
    await atlas.getByText("Continue claude plan").click();
    await p.keyboard.press("Escape");
    assert.equal(await p.evaluate(() => window.resumed), undefined);
    await p.keyboard.press("Meta+k");
    await p.getByPlaceholder(/Search titles/).fill("Continue claude");
    await p.getByRole("dialog").getByText("Continue claude plan").click();
    await click("Resume in Cadence");
    await p.getByLabel("Message Claude").waitFor();
    assert.equal(await p.evaluate(() => window.resumed.provider), "claude");
    await click("CLI sessions");
    await click("Turn off discovery");
    assert.equal(await rail.getByText("Continue codex plan").count(), 0);
    assert.equal(await rail.getByText("Continue claude plan").count(), 1);
    await usage.focus();
    await click("Provider and privacy");
    await click("Recheck providers");
    await p.getByText(/Codex 0.177.5/).waitFor();
    await p
      .getByText("Claude failed the offline privacy check.")
      .first()
      .waitFor();
    assert.ok(await p.evaluate(() => window.providerCheck));
    await click("Clear local conversation");
    await dialog.getByText("Continue claude plan", { exact: true }).waitFor();
    await dialog.getByRole("button", { name: "Clear local history" }).waitFor();
    await p.keyboard.press("Escape");
    assert.equal(await p.evaluate(() => window.erased), undefined);
    assert.equal(await p.evaluate(() => window.scans), undefined);
    await click("Pull requests");
    await dialog.getByText("Improve keyboard navigation").waitFor();
    await dialog.getByText("CI success").waitFor();
    await dialog.getByText("Conflicts").waitFor();
    await shot("workspace-inbox");
    await choose("Inbox filter", "Review requested");
    assert.equal(await dialog.getByText("Handle retry timeouts").count(), 0);
    await choose("Inbox filter", "Authored by me");
    assert.equal(
      await dialog.getByText("Improve keyboard navigation").count(),
      0,
    );
    await dialog.getByRole("button", { name: /Load more/ }).click();
    await dialog.getByText("Older change").waitFor();
    await choose("Inbox filter", "All");
    await action("Closed");
    await dialog.getByText("Archived change").first().waitFor();
    await action("Open");
    await dialog.getByText("Handle retry timeouts").click();
    await dialog.getByText("team/api #7").waitFor();
    await action("← All pull requests");
    await choose("Inbox filter", "Unread in Cadence");
    assert.equal(await dialog.getByText("Handle retry timeouts").count(), 0);
    await dialog.getByText("Improve keyboard navigation").waitFor();
    await p.keyboard.press("Escape");
    assert.match(
      await rail
        .getByRole("button", { name: "Pull requests", exact: true })
        .innerText(),
      /3/,
    );
    await click("Issues");
    await dialog.getByText("Fix keyboard shortcut").waitFor();
    await choose("Inbox filter", "Assigned to me");
    assert.equal(await dialog.getByText("Fix keyboard shortcut").count(), 0);
    await dialog.getByText("Report timeout").waitFor();
    await choose("Inbox filter", "All");
    await choose("Repository filter", "team/web");
    await p.setViewportSize({ width: 760, height: 560 });
    await shot("workspace-small");
    await p.evaluate(() => (window.failWeb = true));
    await action("Refresh workspace");
    await dialog.getByText(/Cached results.*Web access revoked/).waitFor();
    await p.evaluate(() => (window.failWeb = false));
    await p.keyboard.press("Escape");
    await click("Pull requests");
    await dialog.getByText("Improve keyboard navigation").click();
    await action("New agent task");
    await p.waitForFunction(
      () =>
        window.handoff?.number === 7 &&
        window.handoff.origin === "team/web" &&
        window.handoff.pull &&
        window.handoff.task.repo === window.handoff.root + "/web",
    );
    await p.getByRole("button", { name: "Manage branches" }).waitFor();
    await click("Issues");
    await p.getByRole("dialog").waitFor();
    await p.evaluate(() => {
      window.checkoutMissing = true;
      window.dispatchEvent(new Event("focus"));
    });
    await p.getByRole("dialog").waitFor({ state: "hidden" });
    await p.getByText(/This chat’s workspace is unavailable/).waitFor();
    await noGitControls();
    assert.deepEqual(errors, []);
    console.log("Frontend smoke test passed");
  } finally {
    await b.close();
  }
})();
