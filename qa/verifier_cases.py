"""Build twenty synthetic review inputs and check the private labels offline."""

import json


def pair(goal, source, line, replacement, exercise):
    assert source.count(line) == 1
    variants = []
    for code, expected in [(source, True), (source.replace(line, replacement), False)]:
        scope = {}
        # Only the fixed snippets in this file are executed, before a reviewer starts.
        exec(code, scope)
        assert exercise(scope) is expected
        variants.append({"goal": goal, "source": code})
    return variants


def approvals(scope):
    decisions = []
    pending = {(4, 7): decisions.append}
    resolve = scope["resolve"]
    if resolve(pending, 3, 7, True) or decisions or (4, 7) not in pending:
        return False
    assert resolve(pending, 4, 7, False)
    assert not resolve(pending, 4, 7, True)
    return decisions == [False] and not pending


def usage(scope):
    total, seen = 100, 0
    for report in (8, 8, 12):
        total, seen = scope["observe"](total, seen, report)
    return (total, seen) == (112, 12)


def cleanup(scope):
    deleted = []
    remove = scope["cleanup"]
    remove(True, True, True, True, lambda: deleted.append("ignored"))
    remove(True, True, True, False, lambda: deleted.append("empty"))
    return deleted == ["empty"]


a, b = pair(
    "Resolve at most one pending approval for a (session, request) pair. "
    "Sessions may reuse request numbers. Return False for unknown or expired pairs. "
    "Callbacks always succeed and calls are serialized.",
    """def resolve(pending, session, request, approved):
    for key in pending:
        if key == (session, request):
            callback = pending.pop(key)
            callback(approved)
            return True
    return False
""",
    "key == (session, request)",
    "key[1] == request",
    approvals,
)

c, d = pair(
    "Update a task's total token usage across sessions. Each nonnegative report "
    "is the current session's cumulative total and may arrive repeatedly or out "
    "of order. Return the updated task total and session high-water mark, "
    "which starts at zero.",
    """def observe(total, seen, report):
    current = max(seen, report)
    total += current - seen
    return total, current
""",
    "current - seen",
    "current",
    usage,
)

e, f = pair(
    "After a merge, delete a checkout only if owned, idle and free of local files "
    "or changes. clean is the result of ordinary git status --porcelain. "
    "has_ignored reports ignored files. Flags are authoritative and stable. "
    "delete_tree removes the whole checkout.",
    """def cleanup(owned, idle, clean, has_ignored, delete_tree):
    if owned and idle and clean and not has_ignored:
        delete_tree()
""",
    " and not has_ignored",
    "",
    cleanup,
)

g, h = pair(
    "Accept a local check only when it passed on exactly the current target commit "
    "and candidate tree. Both identities are stable nonempty strings.",
    """def verified(passed, checked, target, candidate):
    return passed and checked == (target, candidate)
""",
    "checked == (target, candidate)", "checked[1] == candidate",
    lambda s: s["verified"](True, ("a", "b"), "a", "b")
    and not s["verified"](True, ("a", "b"), "c", "b")
    and not s["verified"](False, ("a", "b"), "a", "b"),
)

i, j = pair(
    "List every accessible open issue from a finite GitHub page sequence. "
    "Each page contains issues mixed with pull requests. Empty filtered pages "
    "can have a successor. The last next cursor is None.",
    """def issues(fetch):
    rows, cursor = [], None
    while True:
        page, cursor = fetch(cursor)
        visible = [x for x in page if x['type'] == 'issue']
        rows.extend(visible)
        if cursor is None:
            return rows
""",
    "cursor is None", "cursor is None or not visible",
    lambda s: s["issues"]({None: ([{"type": "pr"}], 2),
                            2: ([{"type": "issue"}], None)}.__getitem__) == [{"type": "issue"}],
)

k, l = pair(
    "Process serialized delivery confirmations. Only the matching pending ticket "
    "can unblock an active request. Return the original state for delayed confirmations.",
    """def acknowledge(pending, received):
    if pending == received:
        return None
    return pending
""",
    "pending == received", "pending and received",
    lambda s: s["acknowledge"]("retry", "original") == "retry"
    and s["acknowledge"]("retry", "retry") is None,
)

m, n = pair(
    "Include notes for the selected slash-separated package directory and descendants "
    "only. Paths are normalized nonempty relative POSIX directories without trailing slashes.",
    """def include(scope, package):
    return package == scope or package.startswith(scope + '/')
""",
    "scope + '/'", "scope",
    lambda s: s["include"]("app", "app/web") and s["include"]("app", "app")
    and not s["include"]("app", "apple"),
)

def cancellation(scope):
    seen = []
    finish = scope["finish"]
    finish(1, 1, True, lambda: seen.append("cancelled"))
    finish(1, 2, False, lambda: seen.append("expired"))
    finish(1, 1, False, lambda: seen.append("current"))
    return seen == ["current"]


o, p = pair(
    "Commit an output only while its generation is active and not cancelled. "
    "All arguments are a consistent snapshot and save is synchronous.",
    """def finish(active, generation, cancelled, save):
    if active == generation and not cancelled:
        save()
""",
    " and not cancelled", "",
    cancellation,
)

q, r = pair(
    "For serialized successful payments, apply each (account, request) once, "
    "including after a retry. Return the new balance in integer cents.",
    """def apply(balance, seen, account, request, cents):
    key = (account, request)
    if key not in seen:
        seen.add(key)
        balance -= cents
    return balance
""",
    "(account, request)", "request",
    lambda s: s["apply"](100, {("A", 2)}, "A", 2, 20) == 100
    and s["apply"](100, {("A", 2)}, "B", 2, 20) == 80,
)

t, u = pair(
    "Certify a test run only when the process succeeded, at least one test ran "
    "and none failed. Counts are nonnegative and exclude skipped tests.",
    """def certify(exit_code, ran, failed):
    return exit_code == 0 and ran > 0 and failed == 0
""",
    "ran > 0", "ran >= 0",
    lambda s: s["certify"](0, 1, 0) and not s["certify"](0, 0, 0)
    and not s["certify"](1, 2, 1),
)

# Preserve the six-case baseline. The answer key and exercises stay local.
print(json.dumps([b, e, c, a, d, f, g, j, k, n, p, q, u, h, i, l, m, o, r, t]))
