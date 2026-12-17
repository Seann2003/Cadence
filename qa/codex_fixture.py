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
send(id=2, result={"config": {"analytics": {"enabled": False}, "otel": {
    "exporter": "none", "metrics_exporter": "none", "trace_exporter": "none"}}})
assert not receive("account/read")["refreshToken"]
send(id=5,result={"userId":"fixture"})
request=json.loads(input())
if request["method"]=="account/rateLimits/read":
    assert request["params"]=={"excludeResetCreditDetails":True}
    send(id=6,result={"rateLimitsByLimitId":{"codex":{"primary":{"usedPercent":91,"resetsAt":int(time.time())+3600},"secondary":{"usedPercent":40,"resetsAt":int(time.time())+86400}}},"rateLimitResetCredits":{"availableCount":2}})
    assert sys.stdin.read()==""
    sys.exit()
assert request["method"] in ("thread/start", "thread/resume")
opts=request["params"]
readonly = opts["sandbox"]=="read-only"
review = opts.get("ephemeral", False)
if readonly:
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
send(id=3, result={**opts, "thread": {"id": thread}, "sandbox": {
    "type": "readOnly" if readonly else "workspaceWrite", "networkAccess": False, "writableRoots": []}})
send(method="account/rateLimits/updated",params={"rateLimits":{"primary":{"usedPercent":91,"resetsAt":int(time.time())+3600}}})
turn = receive("turn/start")
goal = turn["input"][0]["text"]
if goal == "accept" or opts.get("model"):
    assert opts["model"] == turn["model"] == "test-model"
    assert opts["serviceTier"] == turn["serviceTier"] == "priority"
    assert turn["effort"] == "high"
send(id=4,result={"turn": {"id":"turn"}})
base = {"threadId":thread,"turnId":"turn"}
if goal == "malformed":
    print("bad data", flush=True)
    sys.exit()
send(id=8,method="item/commandExecution/requestApproval",params={
    **base,"command":"echo test","cwd":os.getcwd(),"kind":"command"})
# Interleave a partial frame and the answer on a different pipe.
print('{"method":"thread/tokenUsage/updated",',end="",flush=True)
answer = json.loads(input())
assert answer == {"id":8, "result":{"decision":goal}}
print('"params":'+json.dumps({**base,"tokenUsage":{"total":{"totalTokens":10}}})+'}',flush=True)
for n in [10,15]:
    send(method="thread/tokenUsage/updated",params={**base,"tokenUsage":{"total":{"totalTokens":n}}})
send(method="item/completed",params={**base,"item":{"id":"msg","type":"agentMessage","text":goal}})
send(method="turn/completed",params={"threadId":thread,"turn":{"id":"turn","status":"completed"}})
