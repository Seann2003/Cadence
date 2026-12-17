import test from "node:test";
import assert from "node:assert/strict";
import { usage, active, needs } from "../src/model.ts";
test("low budget is scoped to known task totals, with separate cap state", () => {
  const u = (tokens, warned = false, budget = 20000) =>
    usage({ tokens, warned, budget });
  assert.equal(u(null).percent, null);
  assert.equal(u(50000, false, 0).warn, false);
  assert.equal(u(17999).warn, false);
  assert.equal(u(18000).warn, true);
  assert.equal(u(18400).remaining, 1600);
  assert.equal(u(19000, true).warn, false);
  assert.equal(u(20000).warn, false);
  assert.equal(u(20100).atCap, true);
});
test("pending permission is live and needs attention, interrupted work is not live", () => {
  for (const [status, live, attention] of [
    ["Approval", true, true],
    ["Interrupted", false, true],
    ["Queued", true, false],
    ["Running", true, false],
    ["Finished", false, false],
    ["Check workspace", false, true],
  ]) {
    assert.equal(active({ status }), live);
    assert.equal(needs({ status }), attention);
  }
});

import { timeline } from "../src/model.ts";
test("routine activity collapses without hiding decisions or answers", () => {
  const rows = timeline(
    ["activity", "activity", "system", "activity", "assistant"].map(
      (role, id) => ({ id, role, body: String(id) }),
    ),
  );
  assert.deepEqual(
    rows.map((r) => r.role),
    ["activity", "system", "activity", "assistant"],
  );
  assert.deepEqual(rows[0].events, ["0", "1"]);
  assert.deepEqual(rows[2].events, ["3"]);
});
import { allowanceWarning, quotaWindow } from "../src/model.ts";
test("shared usage warnings require current reported limits", () => {
  const q = { minutes: 300, used: 90, reset: 1000, dismissed: false };
  assert.equal(quotaWindow(q), "5h");
  assert.equal(allowanceWarning([q], 999999), q);
  assert.equal(allowanceWarning([q], 1000000), undefined);
  assert.equal(
    allowanceWarning(
      [
        { ...q, dismissed: true },
        { ...q, used: 89 },
      ],
      0,
    ),
    undefined,
  );
});
import { resetIn } from "../src/model.ts";
test("usage card shows relative window resets", () => {
  assert.equal(resetIn(14700, 0), "4h 5m");
  assert.equal(resetIn(93600, 0), "1d 2h");
  assert.equal(resetIn(1, 0), "1m");
  assert.equal(resetIn(0, 1000), "0m");
});
