import test from "node:test";
import assert from "node:assert/strict";
import { compactRows, groupedTasks } from "../src/model.ts";

const sidebar = {
  groups: { "/linked": "/main" },
  sessions: [{ group: "/main", repo: "/other", id: "cli", provider: "claude" }],
};
const tasks = [
  { repo: "/main", id: "a", status: "Approval", provider: "claude" },
  { repo: "/linked", id: "b", status: "Running", provider: "codex" },
  { repo: "/else", id: "c", status: "Interrupted", provider: "codex" },
];
test("worktrees share a group while attention is global and CLI history stays separate", () => {
  const groups = groupedTasks(tasks, sidebar, "all", "/else");
  assert.deepEqual([...groups.keys()], ["/main", "/else"]);
  assert.deepEqual(
    groups.get("/main").map((t) => t.id),
    ["a", "b", "cli"],
  );
  assert.deepEqual(
    [...groupedTasks(tasks, sidebar, "project", "/linked").keys()],
    ["/main"],
  );
  assert.deepEqual(
    [...groupedTasks(tasks, sidebar, "needs", "/linked").values()]
      .flat()
      .map((t) => t.id),
    ["a", "c"],
  );
});
test("collapsed history keeps running, blocked, unread and selected tasks accessible", () => {
  const older = Array.from({ length: 7 }, (_, i) => ({
    id: String(i),
    status: "Finished",
    unread: i === 5,
  }));
  assert.deepEqual(
    compactRows([...older, ...tasks], "6").map((t) => t.id),
    ["0", "1", "2", "3", "5", "6", "a", "b", "c"],
  );
});
