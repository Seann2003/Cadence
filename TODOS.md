# Cadence backlog

## Best-of-N

Deferred in D5 (B), 2026-12-17. Revisit once the verifier can distinguish known good and faulty changes and users can bound the cost of parallel attempts.

Compare isolated candidates from the same base against identical tests. Show findings, diffs and usage for human selection. Measure whether the extra attempts improve the result enough to justify their cost.

### Compare multiple candidates

**What:** Rank independent attempts against the same goal and tests.

**Why:** Determine whether extra attempts improve outcomes on difficult work.

**Pros:** Gives the user comparable evidence before selecting a change.

**Cons:** More provider usage, isolated checkouts and ranking errors.

**Context:** Product D5 B. Start with the matched verifier results and usage reports. Leave selection with the user.

**Effort:** M
**Priority:** P3
**Depends on:** Reliable single-candidate verification and measured spend controls.

## Desktop

### Embedded terminal

**What:** Revisit an embedded terminal for task worktrees after the local Mac milestone.

**Why:** Users may want to run commands without leaving the conversation.

**Pros:** Keeps the task directory and shell visible together.

**Cons:** Adds shell supervision, input handling, resource cleanup and platform testing.

**Context:** Engineering D2 A. The first build opens the external terminal. Check actual friction and the cost of keeping terminal sessions alive before revisiting.

**Effort:** M
**Priority:** P3
**Depends on:** Worktree ownership, background lifecycle and a measured memory baseline.
