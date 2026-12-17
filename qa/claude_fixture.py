#!/usr/bin/python3
"""Synthetic Claude stream-JSON peer. No provider credentials or network."""
import json
import os
from pathlib import Path
import sys
import time


def send(**msg):
    print(json.dumps(msg), flush=True)


def option(name):
    return sys.argv[sys.argv.index(name) + 1]


assert all(s in sys.argv for s in ["--restricted", "--safe-mode", "--strict-mcp-config"])
assert not {"ANTHROPIC_API_KEY", "ANTHROPIC_BASE_URL", "OTEL_EXPORTER_OTLP_ENDPOINT"} & os.environ.keys()
assert os.environ["CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC"] == "1"
assert os.environ["OTEL_SDK_DISABLED"] == "true"
for key in ["LOGS", "TRACES", "METRICS"]:
    assert os.environ[f"OTEL_{key}_EXPORTER"] == "none"
assert json.loads(option("--settings"))["permissions"]["ask"] == ["Edit", "Write"]
fork = "--fork-session" in sys.argv
sid = option("--session-id" if "--session-id" in sys.argv else "--resume")
if fork:
    assert option("--resume") != sid
readonly = option("--permission-mode") == "dontAsk"
permission = "dontAsk" if readonly else "default"
tools = list(filter(None, option("--tools").split(",")))
if readonly:
    assert option("--permission-prompts") == "none"
else:
    assert option("--permission-prompt-tool") == "stdio"
assert json.loads(input())["request"]["subtype"] == "initialize"
send(type="system", subtype="ui_invalidate", session_id=sid)
send(type="control_response", response=dict(
    request_id="hello", subtype="success", response=dict(
        pid=os.getpid(), claude_code_version="2.1.346",
        analytics_disabled=not Path("analytics").exists(), remote_control_auto_enable=False,
        current_permission_mode=permission, commands=[],
        account=dict(apiProvider="firstParty", email="private@example.invalid"))))
prompt = json.loads(input())
assert prompt["session_id"] == sid
goal = prompt["message"]["content"]
assert fork == (goal == "accept")
if goal == "review":
    assert tools == [] and "--no-session-persistence" in sys.argv and "--session-id" in sys.argv
elif goal == "resume":
    assert option("--model")=="sonnet" and option("--effort")=="high"
    assert tools == ["Glob", "Grep", "Read"] and "--resume" in sys.argv
elif goal == "malformed":
    print("{", flush=True)
    sys.exit()
else:
    assert tools == (["Task"] if goal == "accept" else []) + ["Edit", "Glob", "Grep", "Read", "Write"]
if goal == "unsafe":
    tools.append("Bash")
init = dict(type="system", subtype="init", claude_code_version="2.1.346", cwd=os.getcwd(),
     session_id=sid, tools=tools, permissionMode=permission, analytics_disabled=True,
     mcp_servers=[], slash_commands=[], additional_directories=[])
send(**init)
if goal in ("steer", "deferred"):
    assert "--replay-user-messages" in sys.argv
    assert "--include-partial-messages" in sys.argv
    for parent, kind in [("child", "text_delta"), (None, "thinking_delta"), (None, "text_delta")]:
        text = "Live progress " if not parent and kind == "text_delta" else "private "
        send(type="stream_event", session_id=sid, parent_tool_use_id=parent,
             event=dict(type="content_block_delta", delta=dict(type=kind, text=text)))
    steer = json.loads(input())
    assert steer["type"] == "user" and steer["session_id"] == sid
    assert steer["message"]["content"] == "check tests" or "Codex findings" in steer["message"]["content"]
    if goal == "deferred":
        send(type="result", session_id=sid, subtype="success", is_error=False,
             result="First reply", usage=dict(input_tokens=4, output_tokens=2))
        send(**init)
    send(**dict(steer, uuid="unrelated", isReplay=True))
    send(**dict(steer, isReplay=True))
    for agent in ["child", None]:
        send(type="system", subtype="compact_boundary", session_id=sid, agent_id=agent)
    send(type="result", session_id=sid, subtype="success", is_error=False,
         result="Claude findings", usage=dict(input_tokens=12, output_tokens=3))
    sys.exit()
send(type="rate_limit_event", rate_limit_info=dict(rateLimitType="five_hour",
     utilization=0.96, resetsAt=int(time.time()) + 3600))
for _ in range(2):
    send(type="assistant", session_id=sid, message=dict(id="same-message",
         usage=dict(input_tokens=7, output_tokens=1), content=[]))
if goal == "accept":
    send(type="system", session_id=sid, subtype="task_started", task_id="private-child",
         description="Check the parser", task_type="local_agent", subagent_type="Explore",
         tool_use_id="op", prompt="do not persist prompt")
    send(type="assistant", session_id=sid, parent_tool_use_id="op", message=dict(
         id="child-message", model="claude-test", usage=dict(input_tokens=90, output_tokens=7),
         content=[dict(type="tool_use", name="Read", input=dict(file_path="/private/app/parser.rs")),
                  dict(type="thinking", thinking="do not persist reasoning")]))
    send(type="system", subtype="task_progress", task_id="private-child",
         description="Checking input", session_id=sid)
    send(type="system", subtype="task_updated", task_id="private-child",
         patch=dict(status="completed"), session_id=sid)
    send(type="system", subtype="task_notification", task_id="private-child", status="completed",
         summary="Checks passed. token=secret-test", session_id=sid)
operation = dict(file_path=str(Path.cwd() / "file"), content="do not persist tool input")


def ask(uid, tool):
    send(type="control_request", request_id=uid,
         request=dict(subtype="can_use_tool", tool_name=tool,
                      input=dict(operation, content="cancelled") if uid == "stale" else operation))


def expect(uid, allow):
    result = json.loads(input())["response"]
    assert result["request_id"] == uid
    if allow:
        assert result["response"] == dict(behavior="allow", updatedInput=operation)
    else:
        assert result["response"]["behavior"] == "deny"


ask("unsupported", "Bash")
expect("unsupported", False)
if goal == "auto":
    operation["file_path"] = str(Path.cwd() / ".env")
    ask("sensitive", "Write")
    expect("sensitive", False)
    operation["file_path"] = str(Path.cwd() / "file")
elif not readonly:
    ask("stale", "Write")
    send(type="control_cancel_request", request_id="stale")
ask("active", "Write")
expect("active", goal in ("accept", "auto"))
send(type="result", session_id="wrong" if goal == "wrong-session" else sid,
     subtype="success", is_error=False, result=goal,
     usage=dict(input_tokens=10, output_tokens=4, cache_read_input_tokens=3,
                cache_creation_input_tokens=2), modelUsage={"total": 300},
     model_usage_since_last_result=({
         "lead": dict(inputTokens=10, outputTokens=4, cacheReadInputTokens=3, cacheCreationInputTokens=2),
         "child": dict(inputTokens=90, outputTokens=7),
     } if goal == "accept" else {}))
