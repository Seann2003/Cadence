// Offline render stress test. No Tauri state, provider requests or real project data.
const assert = require("node:assert/strict");
const { buildSync } = require("esbuild");
const { chromium } = require("playwright");

async function run() {
  const { outputFiles } = buildSync({
    stdin: {
      contents: `
      import {createRoot} from "react-dom/client";
      import {Conversation} from "./src/Conversation";
      import {Diff} from "./src/Diff";
      import "./src/graphite.css";
      const root=createRoot(document.querySelector("#app"));
      const messages=[
        {id:1, role:"claude", body:"**Claude** fixture"},
        ...Array.from({length:1000}, (_,i)=>({id:i+2,role:"activity",body:"Command · "+i})),
        {id:1002,role:"claude_reviewer",body:"![offline](https://example.invalid/ignored)"}
      ];
      const patch=Array.from({length:50000},(_,i)=>i===0?"@@ hunk @@":("+"+i+" synthetic")).join("\\n");
      window.view=mode=>root.render(
        <div className="column grow diff">
          {mode==="diff" ? <Diff patch={patch}/> : <Conversation messages={messages}/>}
        </div>);
      window.view("diff");
      `,
      resolveDir: process.cwd(),
      loader: "tsx",
    },
    jsx: "automatic",
    bundle: true,
    define: { "process.env.NODE_ENV": '"production"' },
    external: ["/fonts/*"],
    outdir: "fixture",
    write: false,
  });
  const browser = await chromium.launch({
    headless: true,
    executablePath:
      "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
  });
  try {
    const page = await browser.newPage({
      viewport: { width: 760, height: 560 },
    });
    page.setDefaultTimeout(4000);
    const errors = [];
    page.on("pageerror", (e) => errors.push(e.message));
    await page.route("**/*", (route) => {
      const url = new URL(route.request().url());
      if (url.origin !== "https://memory.test") {
        errors.push("Unexpected request");
        return route.abort();
      }
      if (url.pathname === "/") {
        return route.fulfill({
          contentType: "text/html",
          body: '<!doctype html><main id="app"></main>',
        });
      }
      return route.abort();
    });
    await page.goto("https://memory.test");
    await page.addStyleTag({
      content: outputFiles.find((f) => f.path.endsWith(".css")).text,
    });
    await page.addScriptTag({
      content: outputFiles.find((f) => f.path.endsWith(".js")).text,
    });
    const rows = page.locator(".ln");
    await page.locator(".hunk").waitFor();
    assert.equal(await rows.first().innerText(), "@@ hunk @@");
    assert.ok((await rows.count()) < 80);
    const code = page.locator(".code");
    await code.evaluate((el) => {
      el.scrollTop = 23000;
    });
    await page.locator('[data-row="1000"]').waitFor();
    assert.equal(
      await page.locator('[data-row="1000"]').innerText(),
      "+1000 synthetic",
    );
    const start = await page.locator('[data-row="1000"]').boundingBox();
    await page.mouse.move(start.x + 8, start.y + 10);
    await page.mouse.down();
    await page.mouse.move(start.x + 64, start.y + 65, { steps: 12 });
    await page.mouse.up();
    const selection = await page.evaluate(() =>
      window.getSelection().toString(),
    );
    assert.ok(selection.includes("+1000 synthetic"));
    assert.ok(selection.includes("+1001 synthetic"));
    await code.evaluate((el) => {
      el.scrollTop += 23 * 40;
    });
    await page.locator('[data-row="1050"]').waitFor();
    assert.equal(
      await page.evaluate(() => window.getSelection().toString()),
      selection,
    );
    await page.setViewportSize({ width: 1280, height: 850 });
    await code.evaluate((el) => {
      el.scrollTop = el.scrollHeight;
    });
    await page.locator('[data-row="49999"]').waitFor();
    const maxRows = await rows.count();
    assert.ok(maxRows < 80);
    await page.evaluate(() => window.view("chat"));
    await page.getByText("Claude · Independent review").waitFor();
    assert.equal(await rows.count(), 0);
    const items = page.locator(".worklog p");
    assert.equal(await items.count(), 0);
    await page.locator(".worklog summary").click();
    await items.last().waitFor();
    assert.equal(await items.count(), 1000);
    await page.locator(".worklog summary").click();
    await items.first().waitFor({ state: "detached" });
    for (let i = 0; i < 100; i++) {
      await page.evaluate(() => window.view("diff"));
      await page.locator(".hunk").waitFor();
      assert.ok((await rows.count()) < 80);
      await page.evaluate(() => window.view("chat"));
      await page.locator(".worklog summary").waitFor();
      assert.equal(await items.count(), 0);
    }
    assert.deepEqual(errors, []);
    console.log(
      `50,000 diff lines, ${maxRows} rows mounted at end, 1,000 collapsed activities, 100 view switches passed`,
    );
  } finally {
    await browser.close();
  }
}
run().catch((error) => {
  console.error(error);
  process.exitCode = 1;
});
