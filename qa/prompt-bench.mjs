import { readFileSync } from "node:fs";
// Synthetic inputs only. js-tiktoken is optional, installed outside the app.
import { pathToFileURL } from "node:url";
import { resolve } from "node:path";
import assert from "node:assert/strict";
const { brief, criteria } = await import(
  pathToFileURL(resolve(process.argv[2] || "src/engineering.ts"))
);
const tokenizer = process.env.TOKENIZER_DIR
  ? (
      await import(
        pathToFileURL(
          resolve(
            process.env.TOKENIZER_DIR,
            "node_modules/js-tiktoken/dist/index.js",
          ),
        )
      )
    ).getEncoding("o200k_base")
  : null;
const goals = JSON.parse(
  readFileSync(new URL("./prompt-cases.json", import.meta.url), "utf8"),
);
for (const mode of ["Quick", "Build", "Thorough", "Debug", "Optimize"]) {
  let bytes = 0,
    tokens = 0,
    goalsOnly = 0;
  for (const goal of goals) {
    const prompt = brief(goal, mode, criteria(goal, mode), "", "", false);
    assert.ok(prompt.startsWith(goal));
    if (mode === "Quick") assert.equal(prompt, goal);
    bytes += Buffer.byteLength(prompt);
    if (tokenizer) {
      tokens += tokenizer.encode(prompt).length;
      goalsOnly += tokenizer.encode(goal).length;
    }
  }
  console.log({
    mode,
    prompts: goals.length,
    bytes,
    ...(tokenizer && { tokens, added: tokens - goalsOnly }),
  });
}
