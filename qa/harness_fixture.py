"""Synthetic ACP and Wire conversations. No account or network access."""
import json
import sys

def read():
    return json.loads(input())

def send(**fields):
    print(json.dumps(dict(jsonrpc="2.0", **fields)), flush=True)

def result(msg, **fields):
    send(id=msg["id"], result=fields)

def cursor(case):
    sid = "4c8167ef-293e-4275-bcc6-aedda1fc82fa"
    def update(kind, text):
        send(method="session/update", params=dict(sessionId=sid, update=dict(
            sessionUpdate=kind, content=dict(type="text", text=text))))

    start = read()
    assert start["params"]["clientCapabilities"] == {}
    result(start, protocolVersion=1, agentCapabilities=dict(loadSession=True))
    new = read()
    if case == "load":
        assert new["method"] == "session/load" and new["params"]["sessionId"] == sid
        update("agent_message_chunk", "old reply")
    else:
        assert new["method"] == "session/new"
    result(new, sessionId=sid, modes=dict(availableModes=[dict(id="ask")]),
           models=dict(availableModels=[dict(modelId="test[effort=high]", name="Test")]))
    mode = read()
    assert mode["params"]["modeId"] == "ask"
    result(mode)
    model = read()
    assert model["params"]["value"] == "test[effort=high]"
    result(model, configOptions=[dict(id="model", currentValue=model["params"]["value"])])
    prompt = read()
    assert prompt["params"]["sessionId"] == sid
    if case == "stop":
        assert read()["method"] == "session/cancel"
        return
    update("agent_thought_chunk", "private")
    send(id=41, method="session/request_permission", params=dict(sessionId=sid))
    assert read()["result"]["outcome"]["outcome"] == "cancelled"
    if case == "wrong":
        sid = "mismatch"
    update("agent_message_chunk", "hello ")
    update("agent_message_chunk", "world")
    result(prompt, stopReason="end_turn")

def kimi(case):
    start = read()
    tools = [tool["name"] for tool in start["params"]["external_tools"]]
    assert tools == ["List", "Read", "Write"]
    result(start, server=dict(version="1.52.0"), protocol_version="1.10",
           hooks=dict(configured={}), external_tools=dict(accepted=tools))
    prompt = read()
    def event(kind, **data):
        send(method="event",params=dict(type=kind,payload=data))
    event("StepBegin",n=1)
    event("ContentPart", type="think", text="private")
    args = dict(path="../escape" if case=="escape" else "proof.txt", content="allowed")
    send(id="call",method="request",params=dict(type="ToolCallRequest",payload=dict(
        id="call",name="Write",arguments=json.dumps(args))))
    reply = read()["result"]
    assert reply["tool_call_id"] == "call"
    assert reply["return_value"]["display"] == []
    assert reply["return_value"]["is_error"] == (case!="approve")
    event("StatusUpdate",context_tokens=20,max_context_tokens=512,
          token_usage=dict(input_other=11,input_cache_creation=2,input_cache_read=4,output=3))
    event("ContentPart", type="text",text="hello world")
    result(prompt,status="finished")

{"cursor":cursor, "kimi":kimi}[sys.argv[1]](sys.argv[2])
