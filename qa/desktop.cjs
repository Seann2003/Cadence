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
        quotas: [],
        tasks: [],
        projects: [],
        local_projects: [],
        approvals: {},
        provider: "0.177.4",
        claude: "2.1.346",
        policies: {},
      };
      window.__TAURI_INTERNALS__ = {
        transformCallback: () => 0,
        invoke: async (cmd, body) => {
          const t = state.tasks[0];
          switch (cmd) {
            case "snapshot":
              return structuredClone(state);
            case "add_project": {
              let path = "/tmp/" + (body.name || "Atlas");
              if (body.source === "new") state.local_projects.push(path);
              state.projects.unshift(path);
              return { path };
            }
            case "select_project":
              state.selected = body.repo;
              return;
            case "set_concurrency":
              state.concurrency = body.limit;
              return;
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
              return [t.id];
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
            case "task_mode":
              t.mode_override = body.mode;
              t.mode =
                body.mode ?? state.policies[t.repo]?.mode ?? "supervised";
              return;
            case "create_task":
              body = body.task;
              state.tasks.unshift({
                ...body,
                local: state.local_projects.includes(body.repo),
                status: "Ready",
                setup_pending: !state.local_projects.includes(body.repo),
                mode_override: body.mode,
                mode:
                  body.mode ?? state.policies[body.repo]?.mode ?? "supervised",
                base: "b63094fd",
                tokens: null,
                last_message_id: null,
                draft: "",
              });
              return body.id;
            case "history":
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
            case "run_task":
              if (body.reviewKey) {
                window.review = body;
                return;
              }
              t.status = "Approval";
              t.last_message_id = 2;
              t.tokens = 18200;
              state.approvals[t.id] = [
                {
                  key: "k",
                  command: "npm run index:local",
                  reason: "Rebuild fixture",
                  cwd: "/tmp/Atlas",
                },
              ];
              return;
            case "respond":
              state.approvals[t.id] = [];
              t.status = "Finished";
              t.last_message_id = 6;
              for (const [name, status] of [
                ["Fix sign-in redirect", "Running"],
                ["Update search index", "Approval"],
                ["Add loading states", "Running"],
                ["Export audit log", "Queued"],
                ["Cache workspace data", "Queued"],
              ])
                state.tasks.push({ ...t, id: name, title: name, status });
              return;
            case "dismiss":
              t.warned = true;
              state.quotas = [
                {
                  id: 1,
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
              state.resets = 2;
              state.quotas = [
                {
                  id: 1,
                  name: "codex",
                  kind: "primary",
                  minutes: 300,
                  reset: Math.floor(Date.now() / 1000) + 14700,
                  used: 94,
                  dismissed: true,
                },
                {
                  id: 2,
                  name: "codex",
                  kind: "secondary",
                  minutes: 10080,
                  reset: Math.floor(Date.now() / 1000) + 93600,
                  used: 51,
                  dismissed: false,
                },
                {
                  id: 3,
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
              return "+ change\n- old";
          }
        },
      };
    });
    await p.goto("https://app.test/");
    const click = (n) =>
      p.getByRole("button", { name: n, exact: true }).first().click();
    const shot = async (n) =>
      process.env.SHOTS &&
      p.screenshot({ path: process.env.SHOTS + "/" + n + ".png" });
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
    await shot("home");
    await p
      .getByRole("button", { name: "Add project", exact: true })
      .last()
      .click();
    await shot("sources");
    await p.getByRole("option", { name: /Local folder/ }).click();

    await p.locator("input[name=title]").fill("Retry failed requests");
    await p.locator("input[type=number]").fill("20000");
    await shot("form");
    await click("Create task");
    await p.waitForSelector("textarea");
    await shot("task");
    await p.fill("textarea", "Please check local indexes.");
    await p.keyboard.press("Enter");
    await click("Send to Codex");
    await p.waitForSelector(".request");
    await shot("approval");
    await click("Dismiss warning");
    await p.getByText("Low Codex allowance").waitFor();
    await p.keyboard.press("Escape");
    await p.locator("#notice").waitFor({ state: "hidden" });
    await click("Allow once");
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
    await click("Ask reviewer");
    await click("Send patch for review");
    await p.waitForFunction(() => window.review?.reviewKey === "f".repeat(64));
    await click("Review changes");
    await click("Apply locally");
    await click("Apply to main");
    await p.waitForFunction(() => window.applied?.key === "f".repeat(64));
    await p.waitForSelector(".worklog");
    await shot("finish");
    const usage = p.getByRole("button", { name: "Usage overview" });
    const card = p.locator("#usage-card");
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
    await click("Parallel tasks");
    await p.getByRole("dialog").waitFor();
    await p.keyboard.press("Escape");
    await card.waitFor({ state: "hidden" });

    assert.equal(await p.evaluate(() => window.historyReads), 2);
    assert.equal(await p.locator(".worklog p").count(), 0);
    await p.locator(".worklog summary").click();
    await p.waitForSelector(".worklog p");
    assert.ok((await p.innerText(".worklog")).includes("retry.ts"));
    await p.getByTitle("Hide sidebar").click();
    assert.equal(await p.locator("aside:visible").count(), 0);
    await p.getByTitle("Show sidebar").click();
    await p.getByTitle("Task actions").click();
    await p.getByText("Open in Terminal").waitFor();
    await p.keyboard.press("Escape");
    await p.setViewportSize({ width: 760, height: 560 });
    assert.ok(await p.evaluate(() => document.body.scrollWidth <= innerWidth));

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
    await p.waitForSelector("select");
    assert.equal(
      await p.locator("select[name=project]").inputValue(),
      "/tmp/Example",
    );
    await p.keyboard.press("Escape");
    await click("Switch project");
    await shot("switch");
    await p.getByRole("combobox").fill("atlas");
    await p.keyboard.press("Enter");
    await p.waitForSelector("textarea");
    await p.keyboard.press("Meta+1");
    await p.getByText("Start your first task").waitFor();
    await p.keyboard.press("Meta+Alt+n");
    await p.getByText("Choose a project", { exact: true }).waitFor();
    await p.keyboard.press("Meta+2");
    await p.waitForSelector("textarea");
    await p.keyboard.press("Meta+k");
    await p.getByPlaceholder(/Search titles/).fill("exponential");
    await p.getByRole("dialog").getByText("Retry failed requests").click();
    await p.waitForSelector("textarea");
    await click("Project settings");
    await p.getByLabel("Trust Claude Code").check();
    await p.getByLabel("Default permissions").selectOption("read-only");
    const command = p.getByLabel("Worktree setup");
    await command.fill("npm ci");
    const save = p.getByRole("button", { name: "Save project settings" });
    assert.ok(await save.isDisabled());
    await p.getByLabel("Approve this exact command").check();
    await command.fill("npm test");
    assert.ok(await save.isDisabled());
    await p.getByLabel("Approve this exact command").check();
    await shot("settings");
    await save.click();
    await p.waitForFunction(
      () =>
        window.savedPolicy?.settings.claude_trusted &&
        window.savedPolicy.approveSetup,
    );
    await p.keyboard.press("Meta+n");
    await p.locator("input[name=title]").fill("Claude test");
    await p.locator("select[name=provider]").selectOption("claude");
    assert.match(
      await p.locator("select[name=mode] option").first().innerText(),
      /Read-only/,
    );
    await click("Create task");
    await click("Read-only");
    await p.locator("select[name=mode]").selectOption("supervised");
    await click("Save permissions");
    await p.getByLabel("Message Claude").fill("Check settings");
    await p.keyboard.press("Enter");
    await p.getByText("npm test", { exact: true }).waitFor();
    await click("Send to Claude");
    await p.getByText("Allow this file change once?").waitFor();
    await click("Add project");
    await p.getByRole("option", { name: /New project/ }).click();
    await p.getByLabel("Project name").fill("Notes");
    await click("Choose folder & create");
    await p.getByText(/Tasks edit this folder directly/).waitFor();
    await p.locator("input[name=title]").fill("Summarize notes");
    await click("Create task");
    await p.getByText("Ready in Notes").waitFor();
    assert.equal(await p.locator("button.changes").count(), 0);
    assert.equal(await p.getByText("Isolated worktree").count(), 0);
    await click("Project settings");
    await p.getByRole("dialog").waitFor();
    assert.equal(await p.getByLabel("Worktree setup").count(), 0);
    await p.keyboard.press("Escape");
    await p.getByLabel("Message Codex").fill("Summarize notes");
    await p.keyboard.press("Enter");
    await p.getByText(/Edits go directly into the original folder/).waitFor();
    assert.deepEqual(errors, []);
    console.log("Frontend smoke test passed");
  } finally {
    await b.close();
  }
})();
