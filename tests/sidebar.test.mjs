import test from "node:test";
import assert from "node:assert/strict";
import { chatStatus, compactRows, sidebarSections } from "../src/model.ts";

const sidebar = {
  groups: { "/linked": "/main" },
  sessions: [{ group: "/main", repo: "/other", id: "cli", provider: "claude" }],
};
const tasks = [
  { repo: "/main", id: "a", status: "Approval", provider: "claude" },
  { repo: "/linked", id: "b", status: "Running", provider: "codex" },
  { repo: "/else", id: "c", status: "Interrupted", provider: "codex" },
];
const all = { projects: null, groups: [] };
const ids = (sections) =>
  Object.fromEntries(sections.map((s) => [s.key, s.rows.map((r) => r.id)]));
test("worktrees share a section, every project gets one and attention is global", () => {
  assert.deepEqual(
    ids(sidebarSections(tasks, sidebar, "all", ["/main", "/empty"], all)),
    { "p//main": ["a", "b", "cli"], "p//else": ["c"], "p//empty": [] },
  );
  assert.deepEqual(
    ids(sidebarSections(tasks, sidebar, "needs", ["/main", "/empty"], all)),
    { "p//main": ["a"], "p//else": ["c"] },
  );
});
test("specific projects filter sections and custom groups take their chats", () => {
  const view = {
    projects: ["/main"],
    groups: [
      { id: "g", name: "Auth", chats: ["b", "c"] },
      { id: "e", name: "Empty", chats: [] },
    ],
  };
  assert.deepEqual(
    ids(sidebarSections(tasks, sidebar, "all", ["/main", "/else"], view)),
    { "g/g": ["b"], "g/e": [], "p//main": ["a", "cli"] },
  );
  assert.deepEqual(
    ids(sidebarSections(tasks, sidebar, "needs", ["/main"], view)),
    { "p//main": ["a"] },
  );
});
test("chat status names approvals, work and completion", () => {
  const label = (status, last_message_id = 1) =>
    chatStatus({ status, last_message_id }).label;
  assert.equal(label("Approval"), "Needs approval");
  assert.equal(label("Running"), "Working");
  assert.equal(label("Finished"), "Done");
  assert.equal(label("Ready", null), "New");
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
