#!/usr/bin/python3
"""Synthetic stdio child, launched only from the Rust test suite."""
import json
import os
import sys
import time

def receive(method):
    value = json.loads(input())
    assert value["method"] == method
    return value["params"]

def send(**kwargs):
    print(json.dumps(kwargs), flush=True)

assert "analytics.enabled=false" in sys.argv
receive("initialize")
send(id=1, result={"userAgent": "cadence/0.177.4 (fixture)"})
receive("initialized")
receive("config/read")
restricted = "hooks" in sys.argv
agents = "agents.enabled=true" in sys.argv
maximum = next((int(arg.split("=")[1]) for arg in sys.argv if arg.startswith("agents.max_threads=")), None)
assert agents == bool(maximum)
assert sys.argv[sys.argv.index("multi_agent")-1] == ("--enable" if agents else "--disable")
features = {key: not restricted for key in ("hooks", "plugins", "apps")}
if restricted:
    for key in features:
        assert sys.argv[sys.argv.index(key)-1] == "--disable"
features["multi_agent"] = agents
send(id=2, result={"config": {"features": features, "agents":dict(enabled=agents,max_concurrent_threads_per_session=maximum), "mcp_servers": {"helper": {"enabled": True}}, "analytics": {"enabled": False}, "otel": {
    "exporter": "none", "metrics_exporter": "none", "trace_exporter": "none"}}})
assert not receive("account/read")["refreshToken"]
send(id=5,result={"userId":"fixture"})
request=json.loads(input())
if request["method"]=="account/rateLimits/read":
    assert request["params"]=={"excludeResetCreditDetails":True}
    send(id=6,result={"rateLimitsByLimitId":{"codex":{"primary":{"usedPercent":91,"resetsAt":int(time.time())+3600},"secondary":{"usedPercent":40,"resetsAt":int(time.time())+86400}}},"rateLimitResetCredits":{"availableCount":2}})
    assert sys.stdin.read()==""
    sys.exit()
assert request["method"] in ("thread/start", "thread/resume", "thread/fork")
opts=request["params"]
readonly = opts["sandbox"]=="read-only"
review = opts.get("ephemeral", False)
auto = opts["sandbox"]=="workspace-write" and opts["approvalPolicy"]=="never"
dangerous = opts["sandbox"]=="danger-full-access"
assert (readonly or auto) == restricted
assert not review or readonly
if restricted:
    assert opts["config"] == {"mcp_servers": {"helper": {"enabled": False}}}
    assert opts["approvalPolicy"]=="never"
elif dangerous:
    assert opts["approvalPolicy"]=="never"
else:
    assert not review and opts["approvalPolicy"]=="on-request" and opts["sandbox"]=="workspace-write"
assert opts["cwd"]==os.getcwd()
thread = "review" if review else ("readonly-builder" if readonly else "thread")
if request["method"] == "thread/resume":
    assert not review
    if opts["threadId"] == "expired":
        send(id=3, error={"code": -32602, "message": "This saved session has expired."})
        sys.exit()
    assert opts["threadId"] == thread
if request["method"] == "thread/fork":
    assert not review and opts["threadId"] == "external" and opts["excludeTurns"]
send(id=3, result={**opts, "thread": {"id": thread, "forkedFromId": opts.get("threadId")}, "sandbox": {
    "type": "readOnly" if readonly else "dangerFullAccess" if dangerous else "workspaceWrite", "networkAccess": False, "writableRoots": []}})
send(method="account/rateLimits/updated",params={"rateLimits":{"primary":{"usedPercent":91,"resetsAt":int(time.time())+3600}}})
if restricted:
    assert receive("mcpServerStatus/list")["threadId"] == thread
    send(id=6, result={"data": [{"name": "helper", "runtimeStatus": "disabled"}]})
turn = receive("turn/start")
goal = turn["input"][0]["text"]
if goal == "accept" or opts.get("model"):
    assert opts["model"] == turn["model"] == "test-model"
    assert opts["serviceTier"] == turn["serviceTier"] == "priority"
    assert turn["effort"] == "high"
send(id=4,result={"turn": {"id":"turn"}})
base = {"threadId":thread,"turnId":"turn"}
if goal.startswith("parallel-probe-"):
    # Model a fixed wait, with a distinct result for each independent workspace.
    time.sleep(0.15)
    send(method="thread/tokenUsage/updated",params={**base,"tokenUsage":{"total":{"totalTokens":15}}})
    send(method="item/completed",params={**base,"item":{"id":"msg","type":"agentMessage","text":goal,"phase":"final_answer"}})
    send(method="turn/completed",params={"threadId":thread,"turn":{"id":"turn","status":"completed"}})
    sys.exit()
if goal in ("steer", "reject"):
    for target, tid in [("child", "turn"), (thread, "stale"), (thread, "turn")]:
        text = "Live progress " if target == thread and tid == "turn" else "private "
        send(method="item/agentMessage/delta", params=dict(threadId=target, turnId=tid, delta=text))
    steer = json.loads(input())
    assert steer["method"] == "turn/steer"
    assert steer["params"]["threadId"] == thread and steer["params"]["expectedTurnId"] == "turn"
    text = steer["params"]["input"][0]["text"]
    assert text == "check tests" or "Claude findings" in text
    if goal == "reject":
        send(id=steer["id"], error={"message": "Turn already ended"})
    else:
        send(id=steer["id"], result={"turnId":"turn"})
    for target in ["child", thread, thread]:
        send(method="item/completed", params=dict(threadId=target, turnId="turn",
             item=dict(id="compact", type="contextCompaction")))
    send(method="item/completed", params=dict(**base, item=dict(
        id="msg", type="agentMessage", text="Codex findings", phase="final_answer")))
    send(method="turn/completed", params=dict(threadId=thread, turn=dict(id="turn", status="completed")))
    sys.exit()
if goal in ("accept", "activity"):
    def item(target, item_type, **data):
        send(method="item/completed", params=dict(threadId=target,turnId="turn",
             item=dict(id=item_type, type=item_type, **data)))
    item("stranger", "agentMessage", text="unrelated message")
    item(thread, "collabAgentToolCall", senderThreadId=thread, tool="spawnAgent",
         receiverThreadIds=["private-child"], agentsStates={"private-child":{"status":"running"}},
         model="gpt-test", prompt="do not persist prompt")
    lookup = json.loads(input())
    assert lookup["method"] == "thread/read"
    assert lookup["params"] == dict(threadId="private-child", includeTurns=False)
    send(id=lookup["id"], result=dict(thread=dict(id="private-child",
        source=dict(subAgent=dict(thread_spawn=dict(parent_thread_id=thread))),
        agentNickname="Ada", agentRole="explorer")))
    send(method="turn/started", params=dict(threadId="private-child",
         turn=dict(id="child-turn",rootTurnId="turn",status="inProgress")))
    if goal == "accept":
        def ask(number, target, turn_id):
            send(id=number,method="item/commandExecution/requestApproval",params=dict(
                threadId=target,turnId=turn_id,command="echo stale" if number==22 else "echo child",cwd=os.getcwd(),kind="command"))
        for number, target, turn_id in [(20,"stranger","child-turn"), (21,"private-child","stale")]:
            ask(number,target,turn_id)
            assert json.loads(input()) == dict(id=number, result=dict(decision="decline"))
        ask(22,"private-child","child-turn")
        send(method="serverRequest/resolved", params=dict(threadId="private-child",requestId=22))
        ask(23,"private-child","child-turn")
        send(method="serverRequest/resolved", params=dict(threadId="stranger",requestId=23))
        assert json.loads(input()) == dict(id=23,result=dict(decision="accept"))
    for n in [5, 9, 9]:
        send(method="thread/tokenUsage/updated", params=dict(threadId="private-child",
             turnId="child-turn", tokenUsage=dict(total=dict(totalTokens=n))))
    item("private-child", "commandExecution", command="do not persist command", status="completed",
         commandActions=[dict(type="read", path="/private/app/parser.rs")])
    item("private-child", "agentMessage", text="Code checked", phase="final_answer")
    if goal == "accept":
        # A replacement turn outside this run must invalidate the old turn
        # even when its completion event has not arrived yet.
        send(method="turn/started", params=dict(threadId="private-child",
             turn=dict(id="another-turn", rootTurnId="other-root", status="inProgress")))
        ask(24, "private-child", "child-turn")
        assert json.loads(input()) == dict(id=24, result=dict(decision="decline"))
    item(thread, "subAgentActivity", agentThreadId="private-child",agentPath="/root/Ada",kind="completed")
    send(method="turn/completed", params=dict(threadId="private-child",turn=dict(id="child-turn",status="completed")))
    if goal == "activity":
        goal = "decline"
if goal == "malformed":
    print("bad data", flush=True)
    sys.exit()
send(id=8,method="item/commandExecution/requestApproval",params={
    **base,"command":"echo test","cwd":os.getcwd(),"kind":"command"})
# Interleave a partial frame and the answer on a different pipe.
print('{"method":"thread/tokenUsage/updated",',end="",flush=True)
answer = json.loads(input())
if goal in ("auto", "dangerous"):
    assert (auto if goal == "auto" else dangerous)
    goal_decision = "decline"
else:
    goal_decision = goal
assert answer == {"id":8, "result":{"decision":goal_decision}}
print('"params":'+json.dumps({**base,"tokenUsage":{"total":{"totalTokens":10}}})+'}',flush=True)
for n in [10,15]:
    send(method="thread/tokenUsage/updated",params={**base,"tokenUsage":{"total":{"totalTokens":n}}})
send(method="item/completed",params={**base,"item":{"id":"msg","type":"agentMessage","text":goal}})
send(method="turn/completed",params={"threadId":thread,"turn":{"id":"turn","status":"completed"}})
