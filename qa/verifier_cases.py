"""Build six synthetic review inputs and check the private labels offline."""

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

# The private key and exercises never enter any model request.
print(json.dumps([b, e, c, a, d, f]))
